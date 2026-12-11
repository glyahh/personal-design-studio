use crate::{
    asset_preview::{credential, Package},
    library::{trusted, Entry, Library, Record},
    notion,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::{header, Client, StatusCode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use tauri::{State, WebviewWindow};
use uuid::Uuid;

const INDEX: &str = "studio-library/v1";
const MAX_FILE: usize = 96 * 1024 * 1024;
const NETWORK: &str = "GitHub 连接失败，本机修改已保留";
const ACCESS: &str = "请检查素材仓库及 GitHub Contents 权限";
type Result<T> = std::result::Result<T, String>;
#[derive(Serialize, Deserialize)]
struct Envelope {
    version: u8,
    entry: Entry,
    files: Option<Package>,
}
#[derive(Deserialize)]
struct Listing {
    name: String,
    sha: String,
}
struct Remote<'a> {
    client: &'a Client,
    url: String,
    token: String,
}

impl Remote<'_> {
    fn get(&self, path: &str) -> reqwest::RequestBuilder {
        self.client
            .get(format!("{}{}", self.url, path))
            .bearer_auth(&self.token)
    }
    async fn index(&self) -> Result<BTreeMap<String, String>> {
        let response = self
            .get(&format!("/contents/{INDEX}"))
            .send()
            .await
            .map_err(|_| NETWORK)?;
        if response.status() == StatusCode::NOT_FOUND {
            let repo = self.get("").send().await.map_err(|_| NETWORK)?;
            if !repo.status().is_success() {
                return Err(ACCESS.into());
            }
            return Ok(BTreeMap::new());
        }
        let list: Vec<Listing> = serde_json::from_slice(&bounded(response, 5 * 1024 * 1024).await?)
            .map_err(|_| NETWORK)?;
        if list.len() >= 1000 {
            return Err("远端目录不完整，暂停同步".into());
        }
        Ok(list
            .into_iter()
            .filter_map(|file| {
                let id = file.name.strip_suffix(".json")?;
                if Uuid::parse_str(id).is_err()
                    || file.sha.len() != 40
                    || !file.sha.bytes().all(|c| c.is_ascii_hexdigit())
                {
                    return None;
                }
                Some((id.to_owned(), file.sha))
            })
            .collect())
    }
    async fn download(&self, id: &str, sha: &str) -> Result<Envelope> {
        let response = self
            .get(&format!("/git/blobs/{sha}"))
            .header(header::ACCEPT, "application/vnd.github.raw+json")
            .send()
            .await
            .map_err(|_| NETWORK)?;
        let body = bounded(response, MAX_FILE).await?;
        let envelope: Envelope = serde_json::from_slice(&body).map_err(|_| "无法读取远端素材包")?;
        if envelope.version != 1 || envelope.entry.item.id != id {
            return Err("远端素材版本不匹配".into());
        }
        Ok(envelope)
    }
    async fn push(&self, record: &Record, library: &Library) -> Result<String> {
        let id = &record.entry.item.id;
        let payload = Envelope {
            version: 1,
            entry: record.entry.clone(),
            files: record
                .entry
                .version_key
                .as_deref()
                .map(|key| library.pack(key))
                .transpose()?,
        };
        let bytes = serde_json::to_vec(&payload).map_err(|_| NETWORK)?;
        if bytes.len() > MAX_FILE {
            return Err("此素材超过单次同步大小上限".into());
        }
        let mut request = serde_json::json!({"message":format!("Update studio asset {id}"),"content":STANDARD.encode(bytes)});
        if let Some(base) = &record.base {
            request["sha"] = base.clone().into();
        }
        let current = library.lookup(id)?.ok_or(NETWORK)?;
        if !current.shared
            || current.revision != record.revision
            || library.setting("sync")?.as_deref() != Some("both")
        {
            return Err("同步设置或内容已变化，将在下次同步重试".into());
        }
        let response = self
            .client
            .put(format!("{}/contents/{INDEX}/{id}.json", self.url))
            .bearer_auth(&self.token)
            .json(&request)
            .send()
            .await
            .map_err(|_| NETWORK)?;
        if matches!(
            response.status(),
            StatusCode::CONFLICT | StatusCode::UNPROCESSABLE_ENTITY
        ) {
            return Err("远端有新版本，请重新同步".into());
        }
        let body: serde_json::Value =
            serde_json::from_slice(&bounded(response, 1024 * 1024).await?).map_err(|_| NETWORK)?;
        body["content"]["sha"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| NETWORK.into())
    }
}

async fn bounded(mut response: reqwest::Response, max: usize) -> Result<Vec<u8>> {
    if matches!(
        response.status(),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
    ) {
        return Err(ACCESS.into());
    }
    if !response.status().is_success() {
        return Err(NETWORK.into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| NETWORK)? {
        if chunk.len() > max - body.len() {
            return Err("远端素材过大".into());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

async fn reconcile(library: &Library, remote: &Remote<'_>, push: bool) -> Result<()> {
    let index = remote.index().await?;
    for (id, sha) in &index {
        let current = library.lookup(id)?;
        if current
            .as_ref()
            .is_some_and(|r| !r.shared || r.base.as_ref() == Some(sha) || r.conflict)
        {
            continue;
        }
        let incoming = remote.download(id, sha).await?;
        let key = incoming
            .files
            .as_ref()
            .map(|pack| library.stage(pack))
            .transpose()?;
        if key != incoming.entry.version_key {
            return Err("远端文件与清单不符，本地版本已保留".into());
        }
        if let Some(local) = &current {
            if local.entry == incoming.entry {
                library.acknowledge(id, &local.revision, sha)?;
                continue;
            }
            if local.dirty {
                library.conflict(id, &local.revision, sha)?;
                continue;
            }
        }
        library.save(
            incoming.entry,
            current.as_ref().map(|r| r.revision.as_str()),
            true,
            Some(sha),
        )?;
    }
    if push {
        for local in library
            .records()?
            .into_iter()
            .filter(|r| r.shared && r.dirty && !r.conflict)
        {
            let id = &local.entry.item.id;
            if local.base.as_ref() != index.get(id) {
                continue;
            }
            let sha = remote.push(&local, library).await?;
            library.acknowledge(id, &local.revision, &sha)?;
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn sync_library(window: WebviewWindow, library: State<'_, Library>) -> Result<()> {
    trusted(&window)?;
    let _locked = library.sync_lock.lock().await;
    let mode = library
        .setting("sync")?
        .unwrap_or_else(|| "pull".to_owned());
    if mode == "off" {
        return Ok(());
    }
    let repo = library
        .repository
        .as_ref()
        .ok_or("未配置 GitHub 素材仓库")?;
    let remote = Remote {
        url: format!("https://api.github.com/repos/{repo}"),
        client: notion::cloud_client().map_err(|_| NETWORK)?,
        token: credential().map_err(|_| "请配置 GitHub 素材仓库凭据")?,
    };
    reconcile(&library, &remote, mode == "both").await?;
    library.set("lastSync", &chrono::Utc::now().to_rfc3339())
}

#[tauri::command]
pub async fn resolve_conflict(
    window: WebviewWindow,
    library: State<'_, Library>,
    id: String,
    local: bool,
) -> Result<()> {
    trusted(&window)?;
    let _locked = library.sync_lock.lock().await;
    library.resolve(&id, local)
}
#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        routing::{get, put},
        Router,
    };
    use serde_json::{json, Value};
    use std::sync::{Arc, Mutex};

    #[tokio::test]
    async fn test_server_publishes_only_shared_records_and_honors_conflicts() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path().into()).unwrap();
        lib.set("sync", "both").unwrap();
        let id = Uuid::new_v4().to_string();
        let mut entry:Entry=serde_json::from_value(json!({"id":id,"name":"One","kind":"组件","status":"仅参考",
          "favorite":false,"notionUrl":"","license":"","lastEdited":"2026-12-11","tags":[],"technology":[],"versionKey":null})).unwrap();
        lib.save(entry.clone(), None, true, None).unwrap();
        let mut private = entry.clone();
        private.item.id = Uuid::new_v4().to_string();
        lib.save(private, None, false, None).unwrap();
        let contents = Arc::new(Mutex::new(None::<String>));
        let list = contents.clone();
        let put_data = contents.clone();
        let blob = contents.clone();
        let file_id = id.clone();
        let sha = "a".repeat(40);
        let router = Router::new()
            .route(
                "/contents/studio-library/v1",
                get(move || async move {
                    if list.lock().unwrap().is_none() {
                        return "[]".to_owned();
                    }
                    json!([{"name":format!("{file_id}.json"),"sha":"b".repeat(40)}]).to_string()
                }),
            )
            .route(
                &format!("/contents/studio-library/v1/{id}.json"),
                put(move |body: String| async move {
                    let request: Value = serde_json::from_str(&body).unwrap();
                    let payload = STANDARD
                        .decode(request["content"].as_str().unwrap())
                        .unwrap();
                    *put_data.lock().unwrap() = Some(String::from_utf8(payload).unwrap());
                    json!({"content":{"sha":"a".repeat(40)}}).to_string()
                }),
            )
            .route(
                "/git/blobs/{hash}",
                get(move || async move { blob.lock().unwrap().clone().unwrap() }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        let client = Client::builder().no_proxy().build().unwrap();
        let service = Remote {
            client: &client,
            url,
            token: "fixture".into(),
        };
        reconcile(&lib, &service, true).await.unwrap();
        let initial = lib.lookup(&id).unwrap().unwrap();
        assert_eq!(initial.base.as_ref(), Some(&sha));
        assert!(!initial.dirty);
        entry.trashed = true;
        lib.save(entry.clone(), Some(&initial.revision), true, None)
            .unwrap();
        reconcile(&lib, &service, true).await.unwrap();
        let conflicted = lib.lookup(&id).unwrap().unwrap();
        assert!(conflicted.conflict && conflicted.entry.trashed);
        lib.resolve(&id, false).unwrap();
        reconcile(&lib, &service, false).await.unwrap();
        let merged = lib.lookup(&id).unwrap().unwrap();
        assert!(!merged.entry.trashed && !merged.conflict && !merged.dirty);
        assert_eq!(lib.records().unwrap().len(), 2);
        task.abort();
    }
}
