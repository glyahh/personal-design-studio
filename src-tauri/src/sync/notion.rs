use std::{collections::HashSet, time::Duration};

use reqwest::{multipart, Client, Method, RequestBuilder};
use serde_json::{json, Value};
use url::Url;
use uuid::Uuid;

use super::{drive, Input, Target};

mod store;

type Result<T> = std::result::Result<T, String>;
const IMPORT_KEY: &str = "PersonalDesignStudio.Notion";
const API: &str = "https://api.notion.com/v1";
const MIB: usize = 1024 * 1024;
const BAD: &str = "Notion 返回的数据不完整，请重试";
const ACCESS: &str = "无法访问 Notion 页面，请确认已共享给集成并允许读取、插入和更新内容";
const NETWORK: &str = "无法连接 Notion，请检查网络后重试";
const CREDENTIAL: &str = "无法读取 Notion 本机集成，请手动配置";
const IDENTITY: &str = "Notion 工作区或页面已变更，请重新连接";

fn uuid(value: &Value) -> Result<String> {
    Uuid::parse_str(value.as_str().ok_or(BAD)?)
        .map(|id| id.to_string())
        .map_err(|_| BAD.into())
}

fn page_id(location: &str) -> Result<String> {
    let raw = location.trim();
    let invalid = "请输入 Notion 页面链接或页面 ID";
    if let Ok(id) = Uuid::parse_str(raw) {
        return Ok(id.to_string());
    }
    let url = Url::parse(raw).map_err(|_| invalid)?;
    let host = url.host_str().ok_or(invalid)?;
    if url.scheme() != "https"
        || !["notion.so", "notion.site", "notion.com"]
            .iter()
            .any(|domain| host == *domain || host.ends_with(&format!(".{domain}")))
    {
        return Err(invalid.into());
    }
    let path = url
        .path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .ok_or(invalid)?;
    [36, 32]
        .iter()
        .filter_map(|n| path.get(path.len().checked_sub(*n)?..))
        .find_map(|suffix| Uuid::parse_str(suffix).ok())
        .map(|id| id.to_string())
        .ok_or_else(|| invalid.into())
}

fn credential(workspace: &str, slot: Option<&str>) -> Result<keyring::Entry> {
    let name = match slot {
        Some(id) => format!(
            "{IMPORT_KEY}.Sync.{workspace}.{}",
            Uuid::parse_str(id).map_err(|_| CREDENTIAL)?
        ),
        None => IMPORT_KEY.into(),
    };
    keyring::Entry::new_with_target(&name, "PersonalDesignStudio", "studio")
        .map_err(|_| CREDENTIAL.into())
}

struct Api {
    client: Client,
    token: String,
    page: String,
    limit: u64,
}

pub(super) async fn connect(input: &Input, _window: &tauri::WebviewWindow) -> Result<Target> {
    let page = page_id(&input.location)?;
    let manual = !input.secret.trim().is_empty();
    let token = if manual {
        input.secret.trim().to_owned()
    } else {
        credential("", None)?
            .get_password()
            .map_err(|_| CREDENTIAL)?
    };
    let api = Api::new(token, page, 0)?;
    let (workspace, limit, title) = api.identity().await?;
    let slot = manual.then(|| Uuid::new_v4().to_string());
    if manual {
        credential(&workspace, slot.as_deref())?
            .set_password(&api.token)
            .map_err(|_| "无法将 Notion 集成保存到系统凭据管理器")?;
    }
    Ok(Target {
        provider: "notion".into(),
        label: title,
        scope: format!("{workspace}:{}", api.page),
        config: json!({"page":api.page, "workspace":workspace, "slot":slot, "limit":limit}),
    })
}

pub(super) async fn list(target: &Target) -> Result<Vec<String>> {
    let api = Api::from_target(target)?;
    let (workspace, _, _) = api.identity().await?;
    if target.config["workspace"] != workspace {
        return Err(IDENTITY.into());
    }
    api.list().await
}

pub(super) async fn get(target: &Target, key: &str) -> Result<Vec<u8>> {
    Api::from_target(target)?.get(key).await
}

pub(super) async fn put(target: &Target, key: &str, bytes: &[u8]) -> Result<()> {
    Api::from_target(target)?.put(key, bytes).await
}

impl Api {
    fn new(token: String, page: String, limit: u64) -> Result<Self> {
        let client = drive::client()?;
        Ok(Self {
            client,
            token,
            page,
            limit,
        })
    }

    fn from_target(target: &Target) -> Result<Self> {
        let c = &target.config;
        let (workspace, page) = (uuid(&c["workspace"])?, uuid(&c["page"])?);
        if target.scope != format!("{workspace}:{page}") {
            return Err(IDENTITY.into());
        }
        let token = credential(&workspace, c["slot"].as_str())?
            .get_password()
            .map_err(|_| CREDENTIAL)?;
        Self::new(token, page, c["limit"].as_u64().ok_or(BAD)?)
    }

    async fn identity(&self) -> Result<(String, u64, String)> {
        let me = self.read("users/me").await?;
        let bot = &me["bot"];
        let workspace = uuid(&bot["workspace_id"])?;
        let limit = bot["workspace_limits"]["max_file_upload_size_in_bytes"]
            .as_u64()
            .ok_or(BAD)?;
        let page = self.read(&format!("pages/{}", self.page)).await?;
        if uuid(&page["id"])? != self.page || page["in_trash"] != false {
            return Err(ACCESS.into());
        }
        let title = page["properties"]
            .as_object()
            .and_then(|p| p.values().find(|v| v["type"] == "title"))
            .map(|v| store::text(&v["title"]))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("Notion · {}", &self.page[..8]));
        Ok((workspace, limit, title))
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        let base = API;
        self.client
            .request(method, format!("{base}/{path}"))
            .header("Notion-Version", "2026-03-11")
            .bearer_auth(&self.token)
    }

    async fn send(&self, build: impl Fn() -> RequestBuilder) -> Result<Value> {
        for attempt in 0..3 {
            let res = build().send().await.map_err(|_| NETWORK)?;
            match res.status().as_u16() {
                200..=299 => {
                    return serde_json::from_slice(&drive::bytes(res, 8 * MIB, ACCESS).await?)
                        .map_err(|_| BAD.into())
                }
                401 => return Err("Notion 集成已失效，请重新连接".into()),
                403 | 404 => return Err(ACCESS.into()),
                413 => return Err("附件超过 Notion 工作区的文件上限".into()),
                429 | 529 => {
                    let wait = res
                        .headers()
                        .get("retry-after")
                        .and_then(|h| h.to_str().ok()?.parse::<u64>().ok())
                        .unwrap_or(1 << attempt);
                    if attempt == 2 || wait > 60 {
                        return Err(drive::limited(wait));
                    }
                    tokio::time::sleep(Duration::from_secs(wait)).await;
                }
                500..=599 => return Err(NETWORK.into()),
                _ => return Err("Notion 未接受请求，请检查页面权限、素材库结构和附件大小".into()),
            }
        }
        unreachable!()
    }

    async fn read(&self, path: &str) -> Result<Value> {
        self.send(|| self.request(Method::GET, path)).await
    }

    async fn post(&self, path: &str, body: Value) -> Result<Value> {
        self.send(|| self.request(Method::POST, path).json(&body))
            .await
    }

    async fn pages(&self, path: &str, filter: Option<Value>) -> Result<Vec<Value>> {
        let mut seen = HashSet::new();
        let mut query = json!({"page_size":100});
        let mut rows = Vec::new();
        loop {
            let data = match &filter {
                Some(filter) => {
                    query["filter"] = filter.clone();
                    self.post(path, query.clone()).await?
                }
                None => {
                    self.send(|| self.request(Method::GET, path).query(&query))
                        .await?
                }
            };
            if data["request_status"]["type"] == "incomplete" {
                return Err("Notion 查询结果不完整，已暂停同步".into());
            }
            let mut data = data;
            rows.append(data["results"].as_array_mut().ok_or(BAD)?);
            match data["has_more"].as_bool() {
                Some(false) => return Ok(rows),
                Some(true) => {
                    let next = data["next_cursor"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .ok_or(BAD)?;
                    if !seen.insert(next.to_owned()) {
                        return Err(BAD.into());
                    }
                    query["start_cursor"] = json!(next);
                }
                None => return Err(BAD.into()),
            }
        }
    }

    async fn upload(&self, name: &str, mime: &str, bytes: &[u8]) -> Result<String> {
        if bytes.len() as u64 > self.limit {
            return Err(format!(
                "附件超过此 Notion 工作区的单文件上限（{} MiB）",
                self.limit / MIB as u64
            ));
        }
        let part_size = 20 * MIB;
        let count = bytes.len().div_ceil(part_size);
        let mut create = json!({"mode":"single_part","filename":name,"content_type":mime});
        if count > 1 {
            create["mode"] = json!("multi_part");
            create["number_of_parts"] = json!(count);
        }
        let id = uuid(&self.post("file_uploads", create).await?["id"])?;
        let path = format!("file_uploads/{id}");
        let mut result = Value::Null;
        for (i, part) in bytes.chunks(part_size).enumerate() {
            result = self
                .send(|| {
                    let file = multipart::Part::bytes(part.to_vec())
                        .file_name(name.to_owned())
                        .mime_str(mime)
                        .expect("static MIME type");
                    let mut form = multipart::Form::new().part("file", file);
                    if count > 1 {
                        form = form.text("part_number", (i + 1).to_string());
                    }
                    self.request(Method::POST, &format!("{path}/send"))
                        .multipart(form)
                })
                .await?;
        }
        if count > 1 {
            result = self.post(&format!("{path}/complete"), json!({})).await?;
        }
        if result["status"] != "uploaded" || uuid(&result["id"])? != id {
            return Err("Notion 附件上传未完成，请重试".into());
        }
        Ok(id)
    }

    fn download_url(&self, file: &Value) -> Result<Url> {
        if file["type"] != "file" {
            return Err(BAD.into());
        }
        let url = Url::parse(file["file"]["url"].as_str().ok_or(BAD)?).map_err(|_| BAD)?;
        let host = url.host_str().ok_or(BAD)?;
        if url.scheme() != "https"
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
            || !(host.ends_with(".amazonaws.com")
                || host.ends_with(".notion-static.com")
                || host.ends_with(".notionusercontent.com"))
        {
            return Err("Notion 附件地址无效，请重新同步".into());
        }
        Ok(url)
    }
}

pub(super) fn forget(target: &Target) {
    if let (Ok(workspace), Some(slot)) = (
        uuid(&target.config["workspace"]),
        target.config["slot"].as_str(),
    ) {
        if let Ok(entry) = credential(&workspace, Some(slot)) {
            let _ = entry.delete_credential();
        }
    }
}
