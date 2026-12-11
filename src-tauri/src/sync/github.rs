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
use uuid::Uuid;

const API: &str = "https://api.github.com";
const ACCESS: &str = "请检查 GitHub 授权和私有素材仓库的 Contents 权限";
const AUTH: &str = "GitHub 授权失效，请重新连接";
const STORAGE: &str = "studio-library/v2";

#[derive(Serialize, Deserialize)]
struct Token {
    access: String,
}

fn saved_token(config: &Value, saved: &[u8]) -> Result<String> {
    // Device grants and personal tokens used the same vault format before 0.3.2.
    if config.get("clientId").is_some() {
        return Err("请使用 GitHub 个人访问令牌重新连接".into());
    }
    let token: Token = serde_json::from_slice(saved).map_err(|_| KEYCHAIN)?;
    if token.access.trim().is_empty() {
        return Err(AUTH.into());
    }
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

    async fn target(&self) -> Result<Target> {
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
        Ok(Target {
            provider: "github".into(),
            label: format!("GitHub · {}", self.name),
            scope: format!("github:{user_id}:{id}:{branch}:{STORAGE}"),
            config: json!({"name":self.name,"id":id,"user":user_id,"branch":branch}),
        })
    }

    async fn checked(target: &Target) -> Result<Self> {
        let client = drive::client()?;
        let saved = vault(target)?.get_secret().map_err(|_| KEYCHAIN)?;
        let token = saved_token(&target.config, &saved)?;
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

pub(super) async fn connect(input: &Input) -> Result<Target> {
    let name = if input.location.trim().is_empty() {
        crate::config::load()
            .assets_repository()
            .ok_or("请填写 GitHub 私有素材仓库")?
    } else {
        input.location.trim().into()
    };
    let client = drive::client()?;
    let access = match input.secret.trim() {
        "" => credential().map_err(|_| "请填写 GitHub 个人访问令牌")?,
        token => token.to_owned(),
    };
    let repo = Repo::new(client, &name, access)?;
    let mut target = repo.target().await?;
    target.config["credential"] = Uuid::new_v4().to_string().into();
    let saved = serde_json::to_vec(&Token { access: repo.token }).map_err(|_| KEYCHAIN)?;
    vault(&target)?.set_secret(&saved).map_err(|_| KEYCHAIN)?;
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
