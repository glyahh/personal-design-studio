use super::{
    drive::{
        self, bytes, check_key, json, revision, string, vault, Result, INVALID, KEYCHAIN,
        MAX_BYTES, NETWORK,
    },
    Input, Target,
};
use crate::{
    asset_preview::{credential, Package},
    config::checked_repository,
    library::Entry,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::{header, Client, RequestBuilder, StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;
use tauri::Emitter;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

const API: &str = "https://api.github.com";
const OAUTH: &str = "https://github.com/login";
const DEVICE: &str = "https://github.com/login/device";
const ACCESS: &str = "请检查 GitHub 授权和私有素材仓库的 Contents 权限";
const AUTH: &str = "GitHub 授权失效，请重新连接";
const STORAGE: &str = "studio-library/v2";

#[derive(Serialize, Deserialize)]
struct Token {
    access: String,
    refresh: Option<String>,
    expires: Option<i64>,
}

impl Token {
    fn manual(access: String) -> Self {
        Self {
            access,
            refresh: None,
            expires: None,
        }
    }

    fn from_reply(reply: &Value) -> Result<Self> {
        Ok(Self {
            access: string(reply, "access_token").map_err(|_| AUTH)?.into(),
            refresh: reply["refresh_token"].as_str().map(str::to_owned),
            expires: reply["expires_in"]
                .as_i64()
                .map(|n| chrono::Utc::now().timestamp().saturating_add(n)),
        })
    }

    fn store(&self, target: &Target) -> Result<()> {
        vault(target)?
            .set_secret(&serde_json::to_vec(self).map_err(|_| KEYCHAIN)?)
            .map_err(|_| KEYCHAIN.into())
    }
}

async fn oauth(client: &Client, url: &str, fields: &[(&str, &str)]) -> Result<Value> {
    json(
        client
            .post(url)
            .header(header::ACCEPT, "application/json")
            .form(fields)
            .send()
            .await
            .map_err(|_| NETWORK)?,
        AUTH,
    )
    .await
}

async fn login(client: &Client, id: &str, window: &tauri::WebviewWindow) -> Result<Token> {
    let reply = oauth(
        client,
        &format!("{OAUTH}/device/code"),
        &[("client_id", id)],
    )
    .await?;
    let code =
        string(&reply, "user_code").map_err(|_| "请检查 GitHub App 客户端 ID 和设备授权设置")?;
    let device = string(&reply, "device_code")?;
    if reply["verification_uri"] != DEVICE {
        return Err(AUTH.into());
    }
    window
        .emit("sync-auth", json!({"url":DEVICE,"code":code}))
        .map_err(|_| AUTH)?;
    super::open_url(DEVICE)?;
    let mut interval = reply["interval"].as_u64().unwrap_or(5).clamp(1, 900);
    let lifetime = reply["expires_in"].as_u64().unwrap_or(900).min(900);
    timeout(Duration::from_secs(lifetime), async {
        loop {
            sleep(Duration::from_secs(interval)).await;
            let value = oauth(
                client,
                &format!("{OAUTH}/oauth/access_token"),
                &[
                    ("client_id", id),
                    ("device_code", device),
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ],
            )
            .await?;
            match value["error"].as_str() {
                Some("authorization_pending") => continue,
                Some("slow_down") => {
                    interval = value["interval"]
                        .as_u64()
                        .unwrap_or_default()
                        .max(interval + 5)
                        .min(900)
                }
                Some("access_denied") => return Err("已取消 GitHub 授权".into()),
                Some(_) => return Err(AUTH.into()),
                None => return Token::from_reply(&value),
            }
        }
    })
    .await
    .map_err(|_| "GitHub 设备码已过期，请重新连接")?
}

async fn access(client: &Client, target: &Target) -> Result<String> {
    static ROTATION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = ROTATION.lock().await;
    let saved = vault(target)?.get_secret().map_err(|_| KEYCHAIN)?;
    let token: Token = serde_json::from_slice(&saved).map_err(|_| KEYCHAIN)?;
    if token
        .expires
        .is_none_or(|t| t > chrono::Utc::now().timestamp() + 90)
    {
        return Ok(token.access);
    }
    let reply = oauth(
        client,
        &format!("{OAUTH}/oauth/access_token"),
        &[
            ("client_id", string(&target.config, "clientId")?),
            ("grant_type", "refresh_token"),
            ("refresh_token", token.refresh.as_deref().ok_or(AUTH)?),
        ],
    )
    .await?;
    let token = Token::from_reply(&reply)?;
    token.store(target)?;
    Ok(token.access)
}

struct Repo {
    client: Client,
    base: String,
    token: String,
    name: String,
}

impl Repo {
    fn new(client: Client, name: &str, token: String) -> Result<Self> {
        let name =
            checked_repository(name).ok_or("请输入 GitHub 仓库地址，格式为 所有者/仓库名")?;
        if name.eq_ignore_ascii_case("glyahh/personal-design-studio") {
            return Err("请选择私有素材仓库，不能使用客户端源码仓库".into());
        }
        Ok(Self {
            client,
            base: API.into(),
            token,
            name,
        })
    }

    fn request(&self, path: &str) -> RequestBuilder {
        self.client
            .get(format!("{}{path}", self.base))
            .header("X-GitHub-Api-Version", "2022-11-28")
            .bearer_auth(&self.token)
    }

    fn repo(&self, path: &str) -> RequestBuilder {
        self.request(&format!("/repos/{}{path}", self.name))
    }

    async fn inspect(&self) -> Result<Value> {
        let info = json(self.repo("").send().await.map_err(|_| NETWORK)?, ACCESS).await?;
        if info["private"] != true || info["archived"] == true || info["disabled"] == true {
            return Err("请选择仍可用的 GitHub 私有素材仓库".into());
        }
        if info["id"].as_u64().is_none()
            || !string(&info, "full_name")?.eq_ignore_ascii_case(&self.name)
        {
            return Err(ACCESS.into());
        }
        Ok(info)
    }

    async fn app_access(&self, owner: u64, repo: u64) -> Result<()> {
        for page in 1..=100 {
            let response = self
                .request(&format!("/user/installations?per_page=100&page={page}"))
                .send()
                .await
                .map_err(|_| NETWORK)?;
            let data = json(response, ACCESS).await?;
            let installs = data["installations"].as_array().ok_or(INVALID)?;
            for install in installs.iter().filter(|item| {
                item["account"]["id"] == owner
                    && item["permissions"]["contents"] == "write"
                    && item["suspended_at"].is_null()
            }) {
                let id = install["id"].as_u64().ok_or(INVALID)?;
                for n in 1..=100 {
                    let reply = self
                        .request(&format!(
                            "/user/installations/{id}/repositories?per_page=100&page={n}"
                        ))
                        .send()
                        .await
                        .map_err(|_| NETWORK)?;
                    let items = json(reply, ACCESS).await?;
                    let repos = items["repositories"].as_array().ok_or(INVALID)?;
                    if repos
                        .iter()
                        .any(|r| r["id"] == repo && r["private"] == true)
                    {
                        return Ok(());
                    }
                    if repos.len() < 100 {
                        break;
                    }
                }
            }
            if installs.len() < 100 {
                break;
            }
        }
        Err("请将 GitHub App 安装到所选私有仓库，并授予 Contents 读写权限".into())
    }

    async fn target(&self, app: bool) -> Result<Target> {
        let user = json(
            self.request("/user").send().await.map_err(|_| NETWORK)?,
            ACCESS,
        )
        .await?;
        let user_id = user["id"].as_u64().ok_or(ACCESS)?;
        let info = self.inspect().await?;
        let id = info["id"].as_u64().ok_or(INVALID)?;
        let branch = string(&info, "default_branch")?;
        if info["permissions"]["push"] == false {
            return Err(ACCESS.into());
        }
        if app {
            self.app_access(info["owner"]["id"].as_u64().ok_or(INVALID)?, id)
                .await?;
        }
        Ok(Target {
            provider: "github".into(),
            label: format!("GitHub · {}", self.name),
            scope: format!("github:{user_id}:{id}:{branch}:{STORAGE}"),
            config: json!({"name":self.name,"id":id,"user":user_id,"branch":branch}),
        })
    }

    async fn checked(target: &Target) -> Result<Self> {
        let client = drive::client()?;
        let token = access(&client, target).await?;
        let repo = Self::new(client, string(&target.config, "name")?, token)?;
        repo.validate(target).await?;
        Ok(repo)
    }

    async fn validate(&self, target: &Target) -> Result<()> {
        let info = self.inspect().await?;
        if info["id"] != target.config["id"] || info["default_branch"] != target.config["branch"] {
            return Err("GitHub 仓库或默认分支已变更，请重新连接".into());
        }
        let user = json(
            self.request("/user").send().await.map_err(|_| NETWORK)?,
            ACCESS,
        )
        .await?;
        if user["id"] != target.config["user"] {
            return Err(AUTH.into());
        }
        Ok(())
    }

    async fn head(&self, branch: &str) -> Result<Option<String>> {
        let mut url = Url::parse(&format!("{}/repos/{}/git/ref/heads", self.base, self.name))
            .map_err(|_| INVALID)?;
        if branch.split('/').any(|s| matches!(s, "" | "." | "..")) {
            return Err(INVALID.into());
        }
        url.path_segments_mut()
            .map_err(|_| INVALID)?
            .extend(branch.split('/'));
        let response = self
            .client
            .get(url)
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|_| NETWORK)?;
        if matches!(
            response.status(),
            StatusCode::CONFLICT | StatusCode::NOT_FOUND
        ) {
            let list = json(
                self.repo("/branches?per_page=1")
                    .send()
                    .await
                    .map_err(|_| NETWORK)?,
                ACCESS,
            )
            .await?;
            if list.as_array().is_some_and(Vec::is_empty) {
                return Ok(None);
            }
            return Err(ACCESS.into());
        }
        let value = json(response, ACCESS).await?;
        Ok(Some(sha(&value["object"])?.into()))
    }

    async fn directory(&self, branch: &str, path: &str) -> Result<Vec<Value>> {
        let Some(mut hash) = self.head(branch).await? else {
            return Ok(vec![]);
        };
        let mut components = path.split('/');
        loop {
            let response = self
                .repo(&format!("/git/trees/{hash}"))
                .send()
                .await
                .map_err(|_| NETWORK)?;
            let mut tree = json(response, ACCESS).await?;
            if tree["truncated"] != false {
                return Err("GitHub 目录不完整，已暂停同步".into());
            }
            let items = tree["tree"].as_array_mut().ok_or(INVALID)?;
            let Some(name) = components.next() else {
                return Ok(std::mem::take(items));
            };
            let Some(item) = items.iter().find(|entry| entry["path"] == name) else {
                return Ok(vec![]);
            };
            if item["type"] != "tree" {
                return Err(INVALID.into());
            }
            hash = sha(item)?.to_owned();
        }
    }

    async fn read(&self, branch: &str, key: &str) -> Result<Vec<u8>> {
        check_key(key)?;
        let hash = self.head(branch).await?.ok_or("missing")?;
        let response = self
            .repo(&format!("/contents/{STORAGE}/{key}"))
            .query(&[("ref", hash)])
            .header(header::ACCEPT, "application/vnd.github.raw+json")
            .send()
            .await
            .map_err(|_| NETWORK)?;
        if response.status() == StatusCode::NOT_FOUND {
            return Err("missing".into());
        }
        bytes(response, MAX_BYTES, ACCESS).await
    }

    async fn write(&self, branch: &str, key: &str, data: &[u8]) -> Result<()> {
        check_key(key)?;
        if data.len() > MAX_BYTES {
            return Err("素材包超过 GitHub 的单文件大小限制".into());
        }
        let request = json!({"message":"Add studio library data","branch":branch,"content":STANDARD.encode(data)});
        for attempt in 0..2 {
            let response = self
                .client
                .put(format!(
                    "{}/repos/{}/contents/{STORAGE}/{key}",
                    self.base, self.name
                ))
                .bearer_auth(&self.token)
                .header("X-GitHub-Api-Version", "2022-11-28")
                .json(&request)
                .send()
                .await
                .map_err(|_| NETWORK)?;
            match response.status() {
                StatusCode::CREATED => return Ok(()),
                StatusCode::CONFLICT | StatusCode::UNPROCESSABLE_ENTITY => {
                    match self.read(branch, key).await {
                        Ok(value) if value == data => return Ok(()),
                        Err(reason) if reason == "missing" && attempt == 0 => continue,
                        Err(reason) if reason != "missing" => return Err(reason),
                        _ => return Err("GitHub 已有不同内容的同名文件，未覆盖".into()),
                    }
                }
                _ => {
                    bytes(response, 1024 * 1024, ACCESS).await?;
                    return Err(INVALID.into());
                }
            }
        }
        Err(ACCESS.into())
    }
}

fn sha(object: &Value) -> Result<&str> {
    let hash = string(object, "sha")?;
    if hash.len() != 40 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(INVALID.into());
    }
    Ok(hash)
}

pub(super) async fn connect(input: &Input, window: &tauri::WebviewWindow) -> Result<Target> {
    let name = if input.location.trim().is_empty() {
        crate::config::load()
            .assets_repository()
            .ok_or("请填写 GitHub 私有素材仓库")?
    } else {
        input.location.trim().into()
    };
    let client = drive::client()?;
    let id = input.client_id.trim();
    let app = input.secret.trim().is_empty() && !id.is_empty();
    let token = if app {
        login(&client, id, window).await?
    } else if input.secret.trim().is_empty() {
        Token::manual(credential().map_err(|_| "请填写 GitHub App 客户端 ID 或访问令牌")?)
    } else {
        Token::manual(input.secret.trim().to_owned())
    };
    let repo = Repo::new(client, &name, token.access.clone())?;
    let mut target = repo.target(app).await?;
    target.config["credential"] = Uuid::new_v4().to_string().into();
    if app {
        target.config["clientId"] = id.into();
    }
    token.store(&target)?;
    Ok(target)
}

pub(super) async fn list(target: &Target) -> Result<Vec<String>> {
    let repo = Repo::checked(target).await?;
    let items = repo
        .directory(
            string(&target.config, "branch")?,
            &format!("{STORAGE}/revisions"),
        )
        .await?;
    let mut names = Vec::new();
    for item in items {
        if let Some(key) = revision(string(&item, "path")?) {
            if item["type"] != "blob" || item["mode"] != "100644" {
                return Err(INVALID.into());
            }
            names.push(key.to_owned());
        }
    }
    Ok(names)
}

pub(super) async fn get(target: &Target, key: &str) -> Result<Vec<u8>> {
    Repo::checked(target)
        .await?
        .read(string(&target.config, "branch")?, key)
        .await
}

pub(super) async fn put(target: &Target, key: &str, data: &[u8]) -> Result<()> {
    Repo::checked(target)
        .await?
        .write(string(&target.config, "branch")?, key, data)
        .await
}

#[derive(Deserialize)]
struct Envelope {
    version: u8,
    entry: Entry,
    files: Option<Package>,
}

pub(super) async fn legacy(
    target: &Target,
    skip: impl Fn(&str) -> bool,
) -> Result<Vec<(Entry, Option<Package>)>> {
    if target.provider != "github" {
        return Ok(vec![]);
    }
    let repo = Repo::checked(target).await?;
    legacy_records(&repo, string(&target.config, "branch")?, skip).await
}

async fn legacy_records(
    repo: &Repo,
    branch: &str,
    skip: impl Fn(&str) -> bool,
) -> Result<Vec<(Entry, Option<Package>)>> {
    let items = repo.directory(branch, "studio-library/v1").await?;
    let mut records = Vec::new();
    for item in items {
        let Some(id) = string(&item, "path")?.strip_suffix(".json") else {
            continue;
        };
        if Uuid::parse_str(id).is_err() || skip(id) {
            continue;
        }
        if item["type"] != "blob" || item["mode"] != "100644" {
            return Err(INVALID.into());
        }
        let response = repo
            .repo(&format!("/git/blobs/{}", sha(&item)?))
            .header(header::ACCEPT, "application/vnd.github.raw+json")
            .send()
            .await
            .map_err(|_| NETWORK)?;
        let envelope: Envelope = serde_json::from_slice(&bytes(response, MAX_BYTES, ACCESS).await?)
            .map_err(|_| "无法读取旧版 GitHub 素材")?;
        if envelope.version != 1 || envelope.entry.item.id != id {
            return Err(INVALID.into());
        }
        records.push((envelope.entry, envelope.files));
    }
    Ok(records)
}
