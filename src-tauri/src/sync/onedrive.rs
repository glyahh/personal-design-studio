use super::{
    drive::{
        self, bytes, check_key, json, revision, string, vault, Result, INVALID, KEYCHAIN, NETWORK,
    },
    Input, Target,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use reqwest::{header, Client, Response, StatusCode, Url};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::Mutex,
    time::timeout,
};
use uuid::Uuid;

const GRAPH: &str = "https://graph.microsoft.com/v1.0";
const LOGIN: &str = "https://login.microsoftonline.com/common/oauth2/v2.0";
const SCOPE: &str = "offline_access https://graph.microsoft.com/Files.ReadWrite.AppFolder";
const AUTH: &str = "OneDrive 登录失效，请重新连接并允许访问应用目录";
const ACCESS: &str = "无法访问 OneDrive 应用目录，请检查授权和可用空间";
const CHANGED: &str = "OneDrive 账号或目录已变化，请重新连接";
const MAX: usize = 192 * 1024 * 1024;
const CHUNK: usize = 5 * 1024 * 1024;

struct Session {
    token: String,
    expires: Instant,
}

fn sessions() -> &'static Mutex<HashMap<String, Session>> {
    static SESSIONS: std::sync::OnceLock<Mutex<HashMap<String, Session>>> =
        std::sync::OnceLock::new();
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn session(reply: &Value) -> Result<Session> {
    let lifetime = reply["expires_in"]
        .as_u64()
        .unwrap_or(3600)
        .min(86400)
        .saturating_sub(90);
    Ok(Session {
        token: string(reply, "access_token").map_err(|_| AUTH)?.into(),
        expires: Instant::now() + Duration::from_secs(lifetime),
    })
}

async fn exchange(client: &Client, fields: &[(&str, &str)]) -> Result<Value> {
    let response = client
        .post(format!("{LOGIN}/token"))
        .form(fields)
        .send()
        .await
        .map_err(|_| NETWORK)?;
    if response.status() == StatusCode::BAD_REQUEST {
        return Err(AUTH.into());
    }
    json(response, AUTH).await
}

async fn access(client: &Client, target: &Target) -> Result<String> {
    let id = string(&target.config, "credential")?;
    let mut tokens = sessions().lock().await;
    tokens.retain(|_, s| s.expires > Instant::now());
    if let Some(session) = tokens.get(id) {
        return Ok(session.token.clone());
    }
    let key = vault(target)?;
    let refresh = key.get_secret().map_err(|_| KEYCHAIN)?;
    let reply = exchange(
        client,
        &[
            ("client_id", string(&target.config, "clientId")?),
            ("scope", SCOPE),
            ("grant_type", "refresh_token"),
            (
                "refresh_token",
                std::str::from_utf8(&refresh).map_err(|_| KEYCHAIN)?,
            ),
        ],
    )
    .await?;
    let next = session(&reply)?;
    if let Ok(token) = string(&reply, "refresh_token") {
        key.set_secret(token.as_bytes()).map_err(|_| KEYCHAIN)?;
    }
    let access = next.token.clone();
    tokens.insert(id.into(), next);
    Ok(access)
}

fn callback(request: &str, state: &str) -> Option<Result<String>> {
    let path = request
        .lines()
        .next()?
        .strip_prefix("GET ")?
        .split_whitespace()
        .next()?;
    let query = path.strip_prefix("/?")?;
    let params: HashMap<_, _> = url::form_urlencoded::parse(query.as_bytes()).collect();
    if params.get("state")? != state {
        return None;
    }
    Some(
        params
            .get("code")
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .ok_or_else(|| "已取消 OneDrive 授权".into()),
    )
}

async fn wait_for_code(listener: TcpListener, state: &str) -> Result<String> {
    loop {
        let (mut stream, _) = listener.accept().await.map_err(|_| AUTH)?;
        let mut buf = [0u8; 16384];
        let mut length = 0;
        let read = timeout(Duration::from_secs(3), async {
            while length < buf.len() && !buf[..length].contains(&b'\n') {
                let n = stream.read(&mut buf[length..]).await?;
                if n == 0 {
                    break;
                }
                length += n;
            }
            std::io::Result::Ok(())
        })
        .await;
        if !matches!(read, Ok(Ok(()))) {
            continue;
        }
        let result = callback(&String::from_utf8_lossy(&buf[..length]), state);
        let status = if result.is_some() {
            "200 OK"
        } else {
            "400 Bad Request"
        };
        let response = format!("HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n请回到 Personal Design Studio 查看登录结果。");
        let _ = stream.write_all(response.as_bytes()).await;
        if let Some(result) = result {
            return result;
        }
    }
}

async fn login(client: &Client, id: &str) -> Result<Value> {
    Uuid::parse_str(id).map_err(|_| "请填写 Microsoft Entra 桌面应用的客户端 ID")?;
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|_| "无法打开本机登录回调")?;
    let port = listener.local_addr().map_err(|_| AUTH)?.port();
    let redirect = format!("http://localhost:{port}");
    let state = Uuid::new_v4().to_string();
    let verifier = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let url = Url::parse_with_params(
        &format!("{LOGIN}/authorize"),
        &[
            ("client_id", id),
            ("response_type", "code"),
            ("redirect_uri", &redirect),
            ("response_mode", "query"),
            ("scope", SCOPE),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("prompt", "select_account"),
        ],
    )
    .map_err(|_| AUTH)?;
    super::open_url(url.as_str())?;
    let code = timeout(Duration::from_secs(300), wait_for_code(listener, &state))
        .await
        .map_err(|_| "OneDrive 登录已超时，请重新连接")??;
    exchange(
        client,
        &[
            ("client_id", id),
            ("scope", SCOPE),
            ("code", &code),
            ("redirect_uri", &redirect),
            ("grant_type", "authorization_code"),
            ("code_verifier", &verifier),
        ],
    )
    .await
}

fn check_folder(name: &str) -> Result<()> {
    if name.chars().count() > 160
        || name.ends_with('.')
        || name.trim() != name
        || name
            .chars()
            .any(|c| c.is_control() || r#""*:/<>?\|"#.contains(c))
        || name.eq_ignore_ascii_case("studio-library")
    {
        return Err("请输入一个有效的 OneDrive 子文件夹名称".into());
    }
    Ok(())
}

fn segment(value: &str) -> Result<&str> {
    if value.is_empty()
        || matches!(value, "." | "..")
        || value.contains(['/', '\\', '?', '#', ':', '%'])
    {
        return Err(INVALID.into());
    }
    Ok(value)
}

struct Graph {
    client: Client,
    base: String,
    token: String,
}

impl Graph {
    async fn for_target(target: &Target) -> Result<Self> {
        let client = drive::client()?;
        let token = access(&client, target).await?;
        Ok(Self {
            client,
            token,
            base: GRAPH.into(),
        })
    }

    async fn request(&self, url: &str) -> Result<Response> {
        self.client
            .get(url)
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|_| NETWORK.into())
    }

    async fn root(&self) -> Result<(String, String)> {
        let value = json(
            self.request(&format!("{}/me/drive/special/approot", self.base))
                .await?,
            ACCESS,
        )
        .await?;
        let drive = string(&value["parentReference"], "driveId")?;
        let id = folder_id(&value)?;
        Ok((drive.into(), id))
    }

    async fn item(&self, parent: &str, name: &str) -> Result<Option<Value>> {
        let mut url = Url::parse(&format!(
            "{}/me/drive/items/{}:",
            self.base,
            segment(parent)?
        ))
        .map_err(|_| INVALID)?;
        url.path_segments_mut().map_err(|_| INVALID)?.push(name);
        let response = self.request(url.as_str()).await?;
        if response.status() == StatusCode::NOT_FOUND {
            let code = response.json::<Value>().await.map_err(|_| ACCESS)?;
            if code["error"]["code"] == "itemNotFound" {
                return Ok(None);
            }
            return Err(ACCESS.into());
        }
        let item = json(response, ACCESS).await?;
        if !item["remoteItem"].is_null() {
            return Err(CHANGED.into());
        }
        Ok(Some(item))
    }

    async fn child(&self, parent: &str, name: &str, create: bool) -> Result<Option<String>> {
        if let Some(item) = self.item(parent, name).await? {
            return folder_id(&item).map(Some);
        }
        if !create {
            return Ok(None);
        }
        let response = self
            .client
            .post(format!(
                "{}/me/drive/items/{}/children",
                self.base,
                segment(parent)?
            ))
            .bearer_auth(&self.token)
            .json(&json!({"name":name, "folder":{}, "@microsoft.graph.conflictBehavior":"fail"}))
            .send()
            .await
            .map_err(|_| NETWORK)?;
        let folder = if response.status() == StatusCode::CONFLICT {
            self.item(parent, name).await?.ok_or(ACCESS)?
        } else {
            json(response, ACCESS).await?
        };
        folder_id(&folder).map(Some)
    }

    async fn directory(
        &self,
        target: &Target,
        sub: Option<&str>,
        create: bool,
    ) -> Result<Option<String>> {
        let (drive, mut parent) = self.root().await?;
        if target.config["drive"] != drive || target.config["root"] != parent {
            return Err(CHANGED.into());
        }
        let name = target.config["folder"].as_str().ok_or(INVALID)?;
        check_folder(name)?;
        if !name.is_empty() {
            let expected = target.config["folderId"].as_str();
            let found = self
                .child(&parent, name, create && expected.is_none())
                .await?;
            if expected.is_some() && found.as_deref() != expected {
                return Err(CHANGED.into());
            }
            let Some(id) = found else {
                return Ok(None);
            };
            parent = id;
        }
        for part in ["studio-library", "v2"].into_iter().chain(sub) {
            let Some(id) = self.child(&parent, part, create).await? else {
                return Ok(None);
            };
            parent = id;
        }
        Ok(Some(parent))
    }

    async fn revisions(&self, parent: &str) -> Result<Vec<String>> {
        let mut url = Url::parse(&format!(
            "{}/me/drive/items/{}/children?$select=id,name,file&$top=200",
            self.base,
            segment(parent)?
        ))
        .map_err(|_| INVALID)?;
        let origin = url.origin();
        let mut seen = HashSet::new();
        let mut keys = Vec::new();
        loop {
            if url.origin() != origin || !seen.insert(url.clone()) {
                return Err(INVALID.into());
            }
            let page = json(self.request(url.as_str()).await?, ACCESS).await?;
            for file in page["value"].as_array().ok_or(INVALID)? {
                if let Some(key) = revision(string(file, "name")?) {
                    if !file["file"].is_object() {
                        return Err(INVALID.into());
                    }
                    keys.push(key.to_owned());
                }
            }
            if page["@odata.nextLink"].is_null() {
                return Ok(keys);
            }
            url = Url::parse(string(&page, "@odata.nextLink")?).map_err(|_| INVALID)?;
        }
    }

    async fn read(&self, parent: &str, name: &str) -> Result<Vec<u8>> {
        let item = self.item(parent, name).await?.ok_or("missing")?;
        if !item["file"].is_object() {
            return Err(INVALID.into());
        }
        let id = segment(string(&item, "id")?)?;
        let response = self
            .request(&format!("{}/me/drive/items/{id}/content", self.base))
            .await?;
        if !response.status().is_redirection() {
            return bytes(response, MAX, ACCESS).await;
        }
        let location = response
            .headers()
            .get(header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .ok_or(INVALID)?;
        let url = self.transfer_url(location)?;
        let download = self.client.get(url).send().await.map_err(|_| NETWORK)?;
        bytes(download, MAX, ACCESS).await
    }

    fn transfer_url(&self, raw: &str) -> Result<Url> {
        let url = Url::parse(raw).map_err(|_| INVALID)?;
        let https = url.scheme() == "https"
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none();
        if !https {
            return Err(INVALID.into());
        }
        Ok(url)
    }

    async fn upload(&self, parent: &str, name: &str, data: &[u8]) -> Result<()> {
        if data.is_empty() || data.len() > MAX {
            return Err("OneDrive 素材包大小无效".into());
        }
        let response = self
            .client
            .post(format!(
                "{}/me/drive/items/{}:/{name}:/createUploadSession",
                self.base,
                segment(parent)?
            ))
            .bearer_auth(&self.token)
            .json(&json!({"item":{"name":name,"@microsoft.graph.conflictBehavior":"fail"}}))
            .send()
            .await
            .map_err(|_| NETWORK)?;
        if response.status() != StatusCode::CONFLICT {
            let reply = json(response, ACCESS).await?;
            let url = self.transfer_url(string(&reply, "uploadUrl")?)?;
            if self.send_chunks(url, data).await? {
                return Ok(());
            }
        }
        if self.read(parent, name).await? == data {
            Ok(())
        } else {
            Err("OneDrive 已有不同内容的同名文件，未覆盖".into())
        }
    }

    async fn send_chunks(&self, url: Url, data: &[u8]) -> Result<bool> {
        let mut offset = 0;
        let mut retries = 0;
        while offset < data.len() {
            let end = (offset + CHUNK).min(data.len());
            let result = self
                .client
                .put(url.clone())
                .header(
                    header::CONTENT_RANGE,
                    format!("bytes {offset}-{}/{}", end - 1, data.len()),
                )
                .body(data[offset..end].to_vec())
                .send()
                .await;
            let retry = result.as_ref().map_or(true, |r| {
                r.status().is_server_error() || r.status() == StatusCode::RANGE_NOT_SATISFIABLE
            });
            let response = if retry {
                if retries >= 3 {
                    return Err(NETWORK.into());
                }
                retries += 1;
                tokio::time::sleep(Duration::from_millis(250 * retries)).await;
                self.client
                    .get(url.clone())
                    .send()
                    .await
                    .map_err(|_| NETWORK)?
            } else {
                result.map_err(|_| NETWORK)?
            };
            match response.status() {
                StatusCode::CONFLICT | StatusCode::PRECONDITION_FAILED => return Ok(false),
                StatusCode::OK | StatusCode::CREATED if !retry && end == data.len() => {
                    return Ok(true)
                }
                StatusCode::ACCEPTED | StatusCode::OK => {
                    let status = json(response, ACCESS).await?;
                    let start = status["nextExpectedRanges"][0]
                        .as_str()
                        .and_then(|r| r.split_once('-'))
                        .and_then(|(n, _)| n.parse::<usize>().ok())
                        .ok_or(INVALID)?;
                    if start > end || start < offset || (!retry && start == offset) {
                        return Err(INVALID.into());
                    }
                    offset = start;
                }
                _ => {
                    bytes(response, 1024 * 1024, ACCESS).await?;
                    return Err(INVALID.into());
                }
            }
        }
        Err(INVALID.into())
    }
}

fn folder_id(item: &Value) -> Result<String> {
    if !item["folder"].is_object() || !item["remoteItem"].is_null() {
        return Err(CHANGED.into());
    }
    Ok(segment(string(item, "id")?)?.into())
}

pub(super) async fn connect(input: &Input, _window: &tauri::WebviewWindow) -> Result<Target> {
    let folder = input.location.trim();
    check_folder(folder)?;
    let id = input.client_id.trim();
    let client = drive::client()?;
    let reply = login(&client, id).await?;
    let session = session(&reply)?;
    let graph = Graph {
        client,
        base: GRAPH.into(),
        token: session.token.clone(),
    };
    let (drive, root) = graph.root().await?;
    let child = if folder.is_empty() {
        None
    } else {
        graph.child(&root, folder, false).await?
    };
    let credential = Uuid::new_v4().to_string();
    let target = Target {
        provider: "onedrive".into(),
        label: if folder.is_empty() {
            "OneDrive · 应用目录".into()
        } else {
            format!("OneDrive · {folder}")
        },
        scope: format!("onedrive:{drive}:{root}:{}", folder.to_lowercase()),
        config: json!({"drive":drive,"root":root,"folder":folder,"folderId":child,"clientId":id,"credential":credential}),
    };
    let mut tokens = sessions().lock().await;
    vault(&target)?
        .set_secret(
            string(&reply, "refresh_token")
                .map_err(|_| AUTH)?
                .as_bytes(),
        )
        .map_err(|_| KEYCHAIN)?;
    tokens.insert(credential, session);
    Ok(target)
}

pub(super) async fn list(target: &Target) -> Result<Vec<String>> {
    let graph = Graph::for_target(target).await?;
    match graph.directory(target, Some("revisions"), false).await? {
        Some(id) => graph.revisions(&id).await,
        None => Ok(vec![]),
    }
}

pub(super) async fn get(target: &Target, key: &str) -> Result<Vec<u8>> {
    check_key(key)?;
    let (sub, name) = key
        .split_once('/')
        .map_or((None, key), |(d, f)| (Some(d), f));
    let graph = Graph::for_target(target).await?;
    let id = graph
        .directory(target, sub, false)
        .await?
        .ok_or("missing")?;
    graph.read(&id, name).await
}

pub(super) async fn put(target: &Target, key: &str, data: &[u8]) -> Result<()> {
    check_key(key)?;
    let (sub, name) = key
        .split_once('/')
        .map_or((None, key), |(d, f)| (Some(d), f));
    let graph = Graph::for_target(target).await?;
    let id = graph.directory(target, sub, true).await?.ok_or(ACCESS)?;
    graph.upload(&id, name, data).await
}

pub(super) async fn pin(target: &mut Target) -> Result<()> {
    let name = target.config["folder"].as_str().ok_or(INVALID)?;
    if name.is_empty() || !target.config["folderId"].is_null() {
        return Ok(());
    }
    let graph = Graph::for_target(target).await?;
    let (drive, root) = graph.root().await?;
    if target.config["drive"] != drive || target.config["root"] != root {
        return Err(CHANGED.into());
    }
    let id = graph.child(&root, name, false).await?.ok_or(CHANGED)?;
    target.config["folderId"] = id.into();
    Ok(())
}

pub(super) fn forget_session(target: &Target) {
    if let (Ok(mut tokens), Some(id)) =
        (sessions().try_lock(), target.config["credential"].as_str())
    {
        tokens.remove(id);
    }
}
