use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, fs, io::Write, path::PathBuf, sync::Mutex};
use tauri::{State, WebviewWindow};
use uuid::Uuid;

use crate::{
    asset_preview::{self, Package, PreviewTicket},
    catalog::{AuthorizedAsset, CatalogItem},
    config, Studio,
};

type Result<T> = std::result::Result<T, String>;
const STORAGE: &str = "无法读写本机素材库";
const CHANGED: &str = "素材已更新，请重新打开后再操作";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    #[serde(flatten)]
    pub item: CatalogItem,
    pub version_key: Option<String>,
    #[serde(default)]
    pub trashed: bool,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub review: Option<serde_json::Value>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    #[serde(flatten)]
    pub entry: Entry,
    pub revision: String,
    pub shared: bool,
    pub dirty: bool,
    pub conflict: bool,
    #[serde(skip)]
    pub base: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub items: Vec<Record>,
    pub repository: Option<String>,
    pub migration_done: bool,
    pub has_legacy: bool,
    pub pinned: bool,
    pub sync_mode: String,
    pub last_sync: Option<String>,
}
struct Store {
    db: Connection,
    grants: HashMap<String, AuthorizedAsset>,
}
pub struct Library {
    state: Mutex<Store>,
    root: PathBuf,
    pub repository: Option<String>,
    pub legacy: bool,
    pub sync_lock: tokio::sync::Mutex<()>,
    pub migration_lock: tokio::sync::Mutex<()>,
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn query_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<Record> {
    let json: String = row.get(0)?;
    let entry = serde_json::from_str(&json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(Record {
        entry,
        revision: row.get(1)?,
        shared: row.get(2)?,
        dirty: row.get(3)?,
        base: row.get(4)?,
        conflict: row.get(5)?,
    })
}
const COLUMNS: &str = "SELECT body,revision,shared,dirty,base,conflict IS NOT NULL FROM records";
impl Library {
    pub fn open(dir: PathBuf) -> Result<Self> {
        let config = config::load();
        let repository = config.assets_repository().map(|s| s.to_ascii_lowercase());
        let source = config.notion_data_source_id();
        let root = dir.join("library").join("v1");
        fs::create_dir_all(root.join("packs")).map_err(|_| STORAGE)?;
        let mut db = Connection::open(root.join("library.sqlite3")).map_err(|_| STORAGE)?;
        db.execute_batch("PRAGMA journal_mode=WAL;
            CREATE TABLE IF NOT EXISTS records(id TEXT PRIMARY KEY, body TEXT NOT NULL, revision TEXT NOT NULL,
                shared INTEGER NOT NULL,dirty INTEGER NOT NULL,base TEXT,conflict TEXT);
            CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY,value TEXT NOT NULL);").map_err(|_|STORAGE)?;
        if let Some(repo) = &repository {
            let tx = db.transaction().map_err(|_| STORAGE)?;
            let previous: Option<String> = tx
                .query_row(
                    "SELECT value FROM settings WHERE key='repository'",
                    [],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|_| STORAGE)?;
            if previous.as_ref().is_some_and(|old| old != repo) {
                tx.execute_batch(
                    "UPDATE records SET shared=0,dirty=0,base=NULL,conflict=NULL;
                    DELETE FROM settings WHERE key IN ('lastSync','migration');
                    INSERT OR REPLACE INTO settings VALUES ('sync','off');",
                )
                .map_err(|_| STORAGE)?;
            }
            tx.execute(
                "INSERT OR REPLACE INTO settings VALUES ('repository',?1)",
                [repo],
            )
            .map_err(|_| STORAGE)?;
            tx.commit().map_err(|_| STORAGE)?;
        }
        Ok(Self {
            state: Mutex::new(Store {
                db,
                grants: HashMap::new(),
            }),
            root,
            repository,
            legacy: source.is_some(),
            sync_lock: tokio::sync::Mutex::new(()),
            migration_lock: tokio::sync::Mutex::new(()),
        })
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        self.state
            .lock()
            .map_err(|_| STORAGE)?
            .db
            .query_row("SELECT value FROM settings WHERE key=?1", [key], |r| {
                r.get(0)
            })
            .optional()
            .map_err(|_| STORAGE.into())
    }
    pub fn set(&self, key: &str, value: &str) -> Result<()> {
        self.state
            .lock()
            .map_err(|_| STORAGE)?
            .db
            .execute(
                "INSERT OR REPLACE INTO settings VALUES (?1,?2)",
                params![key, value],
            )
            .map_err(|_| STORAGE)?;
        Ok(())
    }
    pub fn records(&self) -> Result<Vec<Record>> {
        let store = self.state.lock().map_err(|_| STORAGE)?;
        let mut query = store.db.prepare(COLUMNS).map_err(|_| STORAGE)?;
        let rows = query.query_map([], query_record).map_err(|_| STORAGE)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|_| STORAGE.into())
    }
    pub fn snapshot(&self) -> Result<Snapshot> {
        Ok(Snapshot {
            items: self.records()?,
            repository: self.repository.clone(),
            has_legacy: self.legacy,
            migration_done: self.setting("migration")?.as_deref() == Some("complete"),
            pinned: self.setting("pinned")?.as_deref() != Some("false"),
            sync_mode: self.setting("sync")?.unwrap_or_else(|| "pull".into()),
            last_sync: self.setting("lastSync")?,
        })
    }
    pub fn lookup(&self, id: &str) -> Result<Option<Record>> {
        let store = self.state.lock().map_err(|_| STORAGE)?;
        store
            .db
            .query_row(&format!("{COLUMNS} WHERE id=?1"), [id], query_record)
            .optional()
            .map_err(|_| STORAGE.into())
    }
    fn pack_path(&self, key: &str) -> Result<PathBuf> {
        if key.len() != 64 || !key.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err("无效素材版本".into());
        }
        Ok(self.root.join("packs").join(key))
    }
    pub fn pack(&self, key: &str) -> Result<Package> {
        asset_preview::read_package(&self.pack_path(key)?, key)
            .map_err(|_| "素材包缺失或损坏".into())
    }
    fn checked_bytes(files: &Package) -> Result<Vec<u8>> {
        if files.len() > 1024 || files.keys().any(|name| !asset_preview::valid_member(name)) {
            return Err("素材包包含无效文件名".into());
        }
        let bytes = serde_json::to_vec(files).map_err(|_| STORAGE)?;
        if bytes.len() > 192 * 1024 * 1024 {
            return Err("素材包过大".into());
        }
        asset_preview::validate_package(files).map_err(|_| "素材包未通过清单或文件校验")?;
        Ok(bytes)
    }
    pub fn stage(&self, files: &Package) -> Result<String> {
        let bytes = Self::checked_bytes(files)?;
        let key = hash(&bytes);
        let path = self.pack_path(&key)?;
        if path.exists() && self.pack(&key).is_ok() {
            return Ok(key);
        }
        let mut temp =
            tempfile::NamedTempFile::new_in(self.root.join("packs")).map_err(|_| STORAGE)?;
        temp.write_all(&bytes).map_err(|_| STORAGE)?;
        temp.as_file().sync_all().map_err(|_| STORAGE)?;
        temp.persist(&path).map_err(|_| STORAGE)?;
        Ok(key)
    }
    pub fn grant(&self, id: &str, key: &str) -> Option<AuthorizedAsset> {
        let path = self.pack_path(key).ok()?;
        let mut store = self.state.lock().ok()?;
        if let Some(old) = store.grants.get(id).filter(|g| g.version.commit_sha == key) {
            return Some(old.clone());
        }
        let rec = store
            .db
            .query_row(&format!("{COLUMNS} WHERE id=?1"), [id], query_record)
            .ok()?;
        if rec.entry.trashed || rec.entry.version_key.as_deref() != Some(key) {
            return None;
        }
        let grant = AuthorizedAsset::installed(id, key, path);
        store.grants.insert(id.to_owned(), grant.clone());
        Some(grant)
    }
    pub fn save(
        &self,
        entry: Entry,
        expected: Option<&str>,
        shared: bool,
        remote: Option<&str>,
    ) -> Result<()> {
        let id = &entry.item.id;
        if Uuid::parse_str(id).is_err()
            || entry.item.name.trim().is_empty()
            || entry.item.name.chars().count() > 255
        {
            return Err("请检查组件名称和编号".into());
        }
        if let Some(cover) = entry.cover.as_ref() {
            if cover.len() > 3 * 1024 * 1024
                || !["image/png", "image/jpeg", "image/webp", "image/gif"]
                    .iter()
                    .any(|mime| cover.starts_with(&format!("data:{mime};base64,")))
            {
                return Err("封面格式或大小不支持".into());
            }
        }
        if let Some(key) = &entry.version_key {
            if !self.pack_path(key)?.is_file() {
                return Err("素材包缺失".into());
            }
        }
        let body = serde_json::to_string(&entry).map_err(|_| STORAGE)?;
        let mut store = self.state.lock().map_err(|_| STORAGE)?;
        let tx = store.db.transaction().map_err(|_| STORAGE)?;
        let old = tx
            .query_row(&format!("{COLUMNS} WHERE id=?1"), [id], query_record)
            .optional()
            .map_err(|_| STORAGE)?;
        if old.as_ref().map(|r| r.revision.as_str()) != expected {
            if old
                .as_ref()
                .is_some_and(|r| r.entry == entry && r.shared == shared)
            {
                return Ok(());
            }
            return Err(CHANGED.into());
        }
        if old.as_ref().is_some_and(|r| r.conflict) {
            return Err("请先处理同步冲突".into());
        }
        let base = remote.or_else(|| old.as_ref().and_then(|r| r.base.as_deref()));
        let revision = Uuid::new_v4().to_string();
        tx.execute("INSERT OR REPLACE INTO records(id,body,revision,shared,dirty,base) VALUES(?1,?2,?3,?4,?5,?6)",
            params![id,body,revision,shared,shared&&remote.is_none(),base]).map_err(|_|STORAGE)?;
        tx.commit().map_err(|_| STORAGE)?;
        if let Some(grant) = store.grants.get(id) {
            if entry.trashed || entry.version_key.as_ref() != Some(&grant.version.commit_sha) {
                grant.revoke();
                store.grants.remove(id);
            }
        }
        Ok(())
    }
    pub fn acknowledge(&self, id: &str, revision: &str, sha: &str) -> Result<()> {
        self.state.lock().map_err(|_|STORAGE)?.db.execute(
            "UPDATE records SET base=?1, dirty=CASE WHEN revision=?2 THEN 0 ELSE dirty END WHERE id=?3 AND shared=1",
            params![sha,revision,id]).map_err(|_|STORAGE)?;
        Ok(())
    }
    pub fn conflict(&self, id: &str, revision: &str, sha: &str) -> Result<()> {
        self.state
            .lock()
            .map_err(|_| STORAGE)?
            .db
            .execute(
                "UPDATE records SET conflict=?1 WHERE id=?2 AND revision=?3 AND shared=1 AND dirty=1",
                params![sha, id,revision],
            )
            .map_err(|_| STORAGE)?;
        Ok(())
    }
    pub fn resolve(&self, id: &str, local: bool) -> Result<()> {
        let store = self.state.lock().map_err(|_| STORAGE)?;
        store.db.execute("UPDATE records SET base=CASE WHEN ?1 THEN conflict ELSE NULL END, dirty=?1, conflict=NULL
          WHERE id=?2 AND conflict IS NOT NULL",params![local,id]).map_err(|_|STORAGE)?;
        Ok(())
    }
}
pub fn trusted(window: &WebviewWindow) -> Result<()> {
    if crate::is_gallery(window) {
        Ok(())
    } else {
        Err("无权访问素材库".into())
    }
}

#[tauri::command]
pub async fn read_library(window: WebviewWindow, library: State<'_, Library>) -> Result<Snapshot> {
    trusted(&window)?;
    library.snapshot()
}
#[tauri::command]
pub async fn save_record(
    window: WebviewWindow,
    library: State<'_, Library>,
    mut entry: Entry,
    files: Option<Package>,
    expected: Option<String>,
    shared: bool,
) -> Result<Snapshot> {
    trusted(&window)?;
    let old = library.lookup(&entry.item.id)?;
    entry.version_key = match files {
        Some(pack) => Some(library.stage(&pack)?),
        None => old.as_ref().and_then(|r| r.entry.version_key.clone()),
    };
    if let Some(old) = old.as_ref() {
        entry.item.last_edited = if expected.is_some() {
            Utc::now().to_rfc3339()
        } else {
            old.entry.item.last_edited.clone()
        };
    }
    library.save(entry, expected.as_deref(), shared, None)?;
    library.snapshot()
}
#[tauri::command]
pub async fn read_package(
    window: WebviewWindow,
    library: State<'_, Library>,
    id: String,
    version_key: String,
) -> Result<Package> {
    trusted(&window)?;
    let grant = library.grant(&id, &version_key).ok_or(CHANGED)?;
    let pack = library.pack(&version_key)?;
    if !grant.is_valid() {
        return Err(CHANGED.into());
    }
    Ok(pack)
}
#[tauri::command]
pub async fn preview_draft(
    window: WebviewWindow,
    library: State<'_, Library>,
    studio: State<'_, Studio>,
    files: Package,
) -> Result<PreviewTicket> {
    trusted(&window)?;
    let bytes = Library::checked_bytes(&files)?;
    let mut stage = tempfile::NamedTempFile::new_in(&library.root).map_err(|_| STORAGE)?;
    stage.write_all(&bytes).map_err(|_| STORAGE)?;
    let grant = AuthorizedAsset::installed("draft", &hash(&bytes), stage.path().to_owned());
    studio
        .previews
        .open(grant, None, false)
        .await
        .map_err(|_| "草稿无法在离线预览中运行".into())
}
#[tauri::command]
pub async fn save_setting(
    window: WebviewWindow,
    library: State<'_, Library>,
    key: String,
    value: String,
) -> Result<()> {
    trusted(&window)?;
    if !matches!(
        key.as_str(),
        "pinned" | "sync" | "agent" | "draft" | "examples"
    ) || value.len() > 8 * 1024 * 1024
    {
        return Err("设置无效".into());
    }
    if key == "sync" && !matches!(value.as_str(), "off" | "pull" | "both") {
        return Err("同步模式无效".into());
    }
    library.set(&key, &value)
}
#[tauri::command]
pub async fn read_setting(
    window: WebviewWindow,
    library: State<'_, Library>,
    key: String,
) -> Result<Option<String>> {
    trusted(&window)?;
    if !matches!(key.as_str(), "agent" | "draft" | "examples") {
        return Err("设置无效".into());
    }
    library.setting(&key)
}

#[tauri::command]
pub async fn migrate_catalog(
    window: WebviewWindow,
    studio: State<'_, Studio>,
    library: State<'_, Library>,
) -> Result<Vec<String>> {
    trusted(&window)?;
    let _lock = library.migration_lock.lock().await;
    let snapshot = studio
        .catalog
        .read()
        .map_err(|_| STORAGE)?
        .filter(|s| s.authorized)
        .ok_or("请先连接旧目录")?;
    if library.repository != snapshot.assets_repository {
        return Err("素材库配置已变化，请重新启动".into());
    }
    let mut missed = vec![];
    for view in snapshot.items {
        let mut item = view.item;
        if item.status == "淘汰" {
            continue;
        }
        let old = library.lookup(&item.id)?;
        if old.as_ref().is_some_and(|r| {
            r.entry.trashed
                || r.dirty
                || r.entry
                    .version_key
                    .as_deref()
                    .is_some_and(|hash| library.pack(hash).is_ok())
        }) {
            continue;
        }
        let mut key = None;
        if let Some(version) = &view.version_key {
            let grant = studio
                .catalog
                .authorize(&item.id, Some(version))
                .ok_or(CHANGED)?;
            match asset_preview::download_package(grant.clone()).await {
                Ok(files) if grant.is_valid() => key = Some(library.stage(&files)?),
                _ => missed.push(item.name.clone()),
            }
        }
        if let Some(prev) = old.as_ref() {
            if key.is_none() {
                continue;
            }
            item.name.clone_from(&prev.entry.item.name);
            item.favorite = prev.entry.item.favorite;
        } else if let Ok(names) = studio.custom_names.read() {
            if let Some(name) = names.get(&item.id) {
                item.name.clone_from(name);
            }
        }
        let entry = Entry {
            item,
            version_key: key,
            trashed: false,
            review: None,
            cover: old.as_ref().and_then(|r| r.entry.cover.clone()),
        };
        library.save(
            entry,
            old.as_ref().map(|r| r.revision.as_str()),
            old.as_ref().is_some_and(|r| r.shared),
            None,
        )?;
    }
    if missed.is_empty() {
        library.set("migration", "complete")?;
    }
    Ok(missed)
}
#[tauri::command]
pub async fn export_package(window: WebviewWindow, encoded: String) -> Result<String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use tauri::Manager;
    trusted(&window)?;
    if encoded.len() > 200 * 1024 * 1024 {
        return Err("导出文件过大".into());
    }
    let bytes = STANDARD.decode(encoded).map_err(|_| "压缩包无效")?;
    let path = window
        .path()
        .download_dir()
        .map_err(|_| "找不到下载目录")?
        .join(format!("studio-{}.zip", Uuid::new_v4()));
    let mut output = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .map_err(|_| STORAGE)?;
    output.write_all(&bytes).map_err(|_| STORAGE)?;
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn capture_studio(window: WebviewWindow) -> Result<String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use webview2_com::{
        CapturePreviewCompletedHandler,
        Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
    };
    use windows::Win32::System::Com::{
        StructuredStorage::CreateStreamOnHGlobal, STREAM_SEEK_END, STREAM_SEEK_SET,
    };
    trusted(&window)?;
    let (send, receive) = tokio::sync::oneshot::channel();
    // WebView2 and the capture stream belong to the UI apartment.
    window
        .with_webview(move |handle| unsafe {
            let Ok(web) = handle.controller().CoreWebView2() else {
                return;
            };
            let Ok(stream) = CreateStreamOnHGlobal(Default::default(), true) else {
                return;
            };
            let buffer = stream.clone();
            let completed = CapturePreviewCompletedHandler::create(Box::new(move |status| {
                status?;
                let mut length = 0;
                buffer.Seek(0, STREAM_SEEK_END, Some(&mut length))?;
                if length == 0 || length > 32 * 1024 * 1024 {
                    return Ok(());
                }
                buffer.Seek(0, STREAM_SEEK_SET, None)?;
                let mut image = vec![0u8; length as usize];
                let mut read = 0;
                buffer
                    .Read(image.as_mut_ptr().cast(), length as u32, Some(&mut read))
                    .ok()?;
                if read as u64 == length {
                    let _ = send.send(image);
                }
                Ok(())
            }));
            let _ = web.CapturePreview(
                COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                &stream,
                &completed,
            );
        })
        .map_err(|_| "无法读取预览画面")?;
    let bytes = tokio::time::timeout(std::time::Duration::from_secs(5), receive)
        .await
        .map_err(|_| "取帧超时")?
        .map_err(|_| "取帧失败")?;
    Ok(format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
}
#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine};
    use serde_json::json;

    pub(super) fn example() -> Entry {
        let id = Uuid::new_v4().to_string();
        serde_json::from_value(json!({"id":id,"name":"Offline example","kind":"组件","status":"待核验","favorite":false,
            "notionUrl":"","license":"","lastEdited":"2026-12-11","tags":[],"technology":[],"versionKey":null})).unwrap()
    }
    fn package() -> Package {
        let bytes = b"<html><body>offline</body></html>";
        let manifest = json!({"version":1,"entry":"preview/index.html","files":[{"path":"preview/index.html","bytes":bytes.len(),"sha256":hash(bytes)}]});
        Package::from([
            ("preview/index.html".into(), STANDARD.encode(bytes)),
            (
                "manifest.json".into(),
                STANDARD.encode(manifest.to_string()),
            ),
        ])
    }

    #[test]
    fn legacy_pinned_setting_is_ignored_on_reopen() {
        let temp = tempfile::tempdir().unwrap();
        let open = || Library::open(temp.path().into()).unwrap();
        let library = open();
        library.set("pinned", "false").unwrap();
        drop(library);
        let reopened = open();
        let snapshot = serde_json::to_value(reopened.snapshot().unwrap()).unwrap();
        assert!(snapshot.get("pinned").is_none());
        assert_eq!(reopened.setting("pinned").unwrap().as_deref(), Some("false"));
    }

    #[tokio::test]
    async fn offline_reopen_preview_stale_edit_and_delete() {
        let temp = tempfile::tempdir().unwrap();
        let open = || Library::open(temp.path().into()).unwrap();
        let original = open();
        let mut entry = example();
        let id = entry.item.id.clone();
        let key = original.stage(&package()).unwrap();
        entry.version_key = Some(key.clone());
        original.save(entry.clone(), None, false, None).unwrap();
        original.save(entry.clone(), None, false, None).unwrap();
        original.set("sync", "off").unwrap();
        drop(original);
        let library = open();
        let snapshot = library.snapshot().unwrap();
        assert_eq!(snapshot.items.len(), 1);
        assert_eq!(snapshot.sync_mode, "off");
        let grant = library.grant(&id, &key).unwrap();
        let server = asset_preview::PreviewServer::default();
        server.mark_guard_ready();
        let ticket = server.open(grant.clone(), None, false).await.unwrap();
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        assert_eq!(
            client
                .get(&ticket.url)
                .send()
                .await
                .unwrap()
                .text()
                .await
                .unwrap(),
            "<html><body>offline</body></html>"
        );
        let revision = library.lookup(&id).unwrap().unwrap().revision;
        entry.trashed = true;
        library
            .save(entry.clone(), Some(&revision), false, None)
            .unwrap();
        assert!(!grant.is_valid());
        assert!(!client
            .get(&ticket.url)
            .send()
            .await
            .unwrap()
            .status()
            .is_success());
        entry.trashed = false;
        assert!(library.save(entry, Some(&revision), false, None).is_err());
        assert!(library.grant(&id, &key).is_none());
    }

    #[test]
    fn package_and_sync_guards_survive_interleaved_edits() {
        let temp = tempfile::tempdir().unwrap();
        let library = Library::open(temp.path().into()).unwrap();
        let mut corrupt = package();
        corrupt.insert("preview/index.html".into(), STANDARD.encode("truncated"));
        assert!(library.stage(&corrupt).is_err());
        let entry = example();
        let id = entry.item.id.clone();
        library.save(entry.clone(), None, true, None).unwrap();
        let first = library.lookup(&id).unwrap().unwrap();
        library
            .save(entry.clone(), Some(&first.revision), false, None)
            .unwrap();
        library.conflict(&id, &first.revision, "new").unwrap();
        library.acknowledge(&id, &first.revision, "old").unwrap();
        let local = library.lookup(&id).unwrap().unwrap();
        assert!(!local.conflict && !local.shared && local.base.is_none());
        library
            .save(entry.clone(), Some(&local.revision), true, None)
            .unwrap();
        let uploaded = library.lookup(&id).unwrap().unwrap();
        let mut renamed = entry;
        renamed.item.name = "New".into();
        library
            .save(renamed, Some(&uploaded.revision), true, None)
            .unwrap();
        library.acknowledge(&id, &uploaded.revision, "old").unwrap();
        let after = library.lookup(&id).unwrap().unwrap();
        assert!(after.dirty);
        assert_eq!(after.entry.item.name, "New");
    }
}
