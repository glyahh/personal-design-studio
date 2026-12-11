use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, OpenOptions},
    future::Future,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Instant,
};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::sync::watch;

use crate::{
    config,
    notion::{self, CatalogError},
};

const CACHE_VERSION: u32 = 1;
const MAX_CACHE_BYTES: usize = 32 * 1024 * 1024;
const MAX_LOG_BYTES: u64 = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetVersion {
    pub path: String,
    pub commit_sha: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogItem {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub status: String,
    pub tags: Vec<String>,
    pub technology: Vec<String>,
    pub rating: Option<f64>,
    pub favorite: bool,
    pub notion_url: String,
    pub original_url: Option<String>,
    pub license: String,
    pub last_edited: String,
    pub version: Option<AssetVersion>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogSnapshot {
    pub synced_at: DateTime<Utc>,
    pub authorized: bool,
    pub assets_repository: Option<String>,
    pub items: Vec<CatalogItemView>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogItemView {
    #[serde(flatten)]
    pub item: CatalogItem,
    pub version_key: Option<String>,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CatalogScope {
    source_id: String,
    repository: Option<String>,
}

impl CatalogScope {
    fn current() -> Option<Self> {
        let config = config::load();
        let source_id = config.notion_data_source_id()?.replace('-', "");
        Some(Self {
            source_id: uuid::Uuid::parse_str(&source_id).ok()?.to_string(),
            repository: config
                .assets_repository()
                .map(|repo| repo.to_ascii_lowercase()),
        })
    }

    fn cache_path(&self, data_dir: &Path) -> PathBuf {
        let scope_key = digest(&[
            &self.source_id,
            self.repository.as_deref().unwrap_or_default(),
        ]);
        data_dir
            .join("catalog")
            .join(format!("v{CACHE_VERSION}-{scope_key}.json"))
    }

    fn version_key(&self, item: &CatalogItem) -> Option<String> {
        if item.kind == "外部资源库" || matches!(item.status.as_str(), "仅参考" | "淘汰")
        {
            return None;
        }
        let repository = self.repository.as_deref()?;
        let version = item.version.as_ref()?;
        Some(digest(&[
            &self.source_id,
            repository,
            &item.id,
            &version.path,
            &version.commit_sha,
        ]))
    }
}

fn digest(fields: &[&str]) -> String {
    let mut hash = Sha256::new();
    for field in fields {
        hash.update((field.len() as u64).to_le_bytes());
        hash.update(field.as_bytes());
    }
    format!("{:x}", hash.finalize())
}

#[derive(Clone)]
pub struct AuthorizedAsset {
    pub repository: String,
    pub version: AssetVersion,
    key: String,
    valid: Arc<AtomicBool>,
    pub local: Option<PathBuf>,
}

impl AuthorizedAsset {
    pub(crate) fn installed(id: &str, hash: &str, path: PathBuf) -> Self {
        Self {
            repository: String::new(),
            version: AssetVersion {
                path: id.into(),
                commit_sha: hash.into(),
            },
            key: hash.into(),
            valid: Arc::new(AtomicBool::new(true)),
            local: Some(path),
        }
    }

    pub fn is_valid(&self) -> bool {
        self.valid.load(Ordering::Acquire)
    }

    pub(crate) fn revoke(&self) {
        self.valid.store(false, Ordering::Release);
    }

    #[cfg(test)]
    pub fn for_test(repository: &str, version: AssetVersion) -> Self {
        Self {
            repository: repository.into(),
            version,
            key: String::new(),
            valid: Arc::new(AtomicBool::new(true)),
            local: None,
        }
    }

    #[cfg(test)]
    pub fn revoke_for_test(&self) {
        self.revoke();
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CatalogCache {
    version: u32,
    scope: CatalogScope,
    synced_at: DateTime<Utc>,
    items: Vec<CatalogItem>,
}

impl CatalogCache {
    fn read(path: &Path, scope: &CatalogScope) -> io::Result<Option<Self>> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let mut bytes = Vec::new();
        file.take((MAX_CACHE_BYTES + 1) as u64)
            .read_to_end(&mut bytes)?;
        if bytes.len() > MAX_CACHE_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let cache: Self = serde_json::from_slice(&bytes)?;
        if cache.version != CACHE_VERSION || &cache.scope != scope || !valid_items(&cache.items) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Some(cache))
    }

    fn write(&self, path: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec(self)?;
        if bytes.len() > MAX_CACHE_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(parent)?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;
        temp.persist(path).map_err(|failure| failure.error)?;
        Ok(())
    }

    fn into_view(self, authorized: bool) -> CatalogSnapshot {
        let items = self
            .items
            .into_iter()
            .map(|item| CatalogItemView {
                version_key: self.scope.version_key(&item),
                item,
            })
            .collect();
        CatalogSnapshot {
            synced_at: self.synced_at,
            authorized,
            assets_repository: self.scope.repository,
            items,
        }
    }
}

fn valid_items(items: &[CatalogItem]) -> bool {
    let mut seen = HashSet::new();
    items.iter().all(|item| {
        !item.id.is_empty()
            && !item.name.trim().is_empty()
            && seen.insert(&item.id)
            && item.version.as_ref().is_none_or(|version| {
                AssetVersion::checked(&version.path, &version.commit_sha).as_ref() == Some(version)
            })
    })
}

#[derive(Clone, Default)]
pub struct CatalogState {
    memory: Arc<Mutex<CatalogMemory>>,
    data_dir: Option<PathBuf>,
}

#[derive(Default)]
struct CatalogMemory {
    scope: Option<CatalogScope>,
    generation: u64,
    checked_cache: bool,
    denied_scopes: HashSet<CatalogScope>,
    snapshot: Option<Arc<CatalogSnapshot>>,
    grants: HashMap<String, AuthorizedAsset>,
    flight: Option<RefreshFlight>,
}

type RefreshResult = Result<Arc<CatalogSnapshot>, CatalogError>;

struct RefreshFlight {
    generation: u64,
    result: watch::Receiver<Option<RefreshResult>>,
}

impl CatalogState {
    pub fn new(data_dir: Option<PathBuf>) -> Self {
        Self {
            data_dir,
            ..Self::default()
        }
    }

    pub fn read(&self) -> Result<Option<CatalogSnapshot>, CatalogError> {
        self.read_with(CatalogScope::current)
    }

    fn read_with(
        &self,
        current_scope: impl FnOnce() -> Option<CatalogScope>,
    ) -> Result<Option<CatalogSnapshot>, CatalogError> {
        let mut memory = self
            .memory
            .lock()
            .map_err(|_| CatalogError::IncompleteResponse)?;
        memory.use_scope(current_scope());
        if !memory.checked_cache {
            memory.checked_cache = true;
            if let Some((path, scope)) = self.cache_path(&memory).zip(memory.scope.as_ref()) {
                let started = Instant::now();
                match CatalogCache::read(&path, scope) {
                    Ok(Some(cache)) => memory.snapshot = Some(Arc::new(cache.into_view(false))),
                    Ok(None) => {}
                    Err(_) => self.diagnose(started, "CacheRead", "Failed"),
                }
            }
        }
        Ok(memory.snapshot.as_deref().cloned())
    }

    pub fn authorize(&self, id: &str, version_key: Option<&str>) -> Option<AuthorizedAsset> {
        self.authorize_with(CatalogScope::current, id, version_key)
    }

    fn authorize_with(
        &self,
        current_scope: impl FnOnce() -> Option<CatalogScope>,
        id: &str,
        version_key: Option<&str>,
    ) -> Option<AuthorizedAsset> {
        let mut memory = self.memory.lock().ok()?;
        memory.use_scope(current_scope());
        let grant = memory.grants.get(id)?;
        version_key
            .is_none_or(|key| grant.key == key)
            .then(|| grant.clone())
    }

    pub async fn refresh(&self) -> Result<CatalogSnapshot, CatalogError> {
        self.refresh_with(CatalogScope::current, |scope| notion::load(scope.source_id))
            .await
    }

    async fn refresh_with<S, L, F>(
        &self,
        current_scope: S,
        load: L,
    ) -> Result<CatalogSnapshot, CatalogError>
    where
        S: Fn() -> Option<CatalogScope> + Clone + Send + 'static,
        L: Fn(CatalogScope) -> F,
        F: Future<Output = notion::SyncResult> + Send + 'static,
    {
        loop {
            let (generation, mut result) = {
                let mut memory = self
                    .memory
                    .lock()
                    .map_err(|_| CatalogError::IncompleteResponse)?;
                memory.use_scope(current_scope());
                let Some(scope) = memory.scope.clone() else {
                    self.diagnose(Instant::now(), "Configuration", "MissingConfig");
                    return Err(CatalogError::MissingConfig);
                };
                if let Some(flight) = memory
                    .flight
                    .as_ref()
                    .filter(|flight| flight.result.has_changed().is_ok())
                {
                    (flight.generation, flight.result.clone())
                } else {
                    let generation = memory.generation;
                    let (sender, result) = watch::channel(None);
                    memory.flight = Some(RefreshFlight {
                        generation,
                        result: result.clone(),
                    });
                    let catalog = self.clone();
                    let current_scope = current_scope.clone();
                    let request = load(scope);
                    tauri::async_runtime::spawn(async move {
                        let started = Instant::now();
                        let reply = request.await;
                        let completed =
                            catalog.finish_refresh(current_scope, generation, started, reply);
                        sender.send_replace(Some(completed));
                    });
                    (generation, result)
                }
            };

            let reply = result
                .wait_for(Option::is_some)
                .await
                .map_err(|_| CatalogError::IncompleteResponse)?;
            let mut memory = self
                .memory
                .lock()
                .map_err(|_| CatalogError::IncompleteResponse)?;
            memory.use_scope(current_scope());
            if memory.generation == generation {
                return reply
                    .as_ref()
                    .ok_or(CatalogError::IncompleteResponse)?
                    .as_deref()
                    .cloned()
                    .map_err(|error| *error);
            }
        }
    }

    fn finish_refresh(
        &self,
        current_scope: impl FnOnce() -> Option<CatalogScope>,
        generation: u64,
        started: Instant,
        reply: notion::SyncResult,
    ) -> RefreshResult {
        let mut memory = self
            .memory
            .lock()
            .map_err(|_| CatalogError::IncompleteResponse)?;
        memory.flight = None;
        memory.use_scope(current_scope());
        if memory.generation != generation {
            self.diagnose(started, "Configuration", "ScopeChanged");
            return Err(CatalogError::MissingConfig);
        }
        let scope = memory.scope.clone().ok_or(CatalogError::MissingConfig)?;
        let path = self.cache_path(&memory);
        let items = match reply {
            Ok(items) if valid_items(&items) => items,
            Ok(_) => {
                self.diagnose(started, "Pagination", "IncompleteResponse");
                return Err(CatalogError::IncompleteResponse);
            }
            Err(failure) => {
                if failure.reason.revokes_access() {
                    memory.revoke();
                    memory.denied_scopes.insert(scope);
                    memory.checked_cache = true;
                    if let Some(path) = path {
                        if fs::remove_file(path)
                            .is_err_and(|error| error.kind() != io::ErrorKind::NotFound)
                        {
                            self.diagnose(started, "CacheRemove", "Failed");
                        }
                    }
                }
                self.diagnose(
                    started,
                    &format!("{:?}", failure.stage),
                    &format!("{:?}", failure.reason),
                );
                return Err(failure.reason);
            }
        };

        let cache = CatalogCache {
            version: CACHE_VERSION,
            scope,
            synced_at: Utc::now(),
            items,
        };
        if let Some(path) = path {
            if cache.write(&path).is_ok() {
                memory.denied_scopes.remove(&cache.scope);
            } else {
                self.diagnose(started, "CacheWrite", "Failed");
            }
        }
        let repository = cache.scope.repository.clone();
        let snapshot = Arc::new(cache.into_view(true));
        memory.apply_snapshot(repository, &snapshot);
        self.diagnose(started, "Complete", "Success");
        Ok(snapshot)
    }

    fn cache_path(&self, memory: &CatalogMemory) -> Option<PathBuf> {
        Some(memory.scope.as_ref()?.cache_path(self.data_dir.as_deref()?))
    }

    fn diagnose(&self, started: Instant, stage: &str, outcome: &str) {
        let entry = format!(
            "{} stage={stage} outcome={outcome} elapsedMs={}\n",
            Utc::now().to_rfc3339(),
            started.elapsed().as_millis()
        );
        let _ = io::stderr().write_all(entry.as_bytes());
        if let Some(dir) = &self.data_dir {
            if fs::create_dir_all(dir).is_ok() {
                let path = dir.join("catalog-sync.log");
                let truncate = path
                    .metadata()
                    .is_ok_and(|metadata| metadata.len() >= MAX_LOG_BYTES);
                if let Ok(mut file) = OpenOptions::new()
                    .create(true)
                    .write(true)
                    .append(!truncate)
                    .truncate(truncate)
                    .open(path)
                {
                    let _ = file.write_all(entry.as_bytes());
                }
            }
        }
    }
}

impl CatalogMemory {
    fn use_scope(&mut self, scope: Option<CatalogScope>) {
        if self.scope != scope {
            self.revoke();
            self.scope = scope;
            self.generation = self.generation.wrapping_add(1);
            self.checked_cache = self
                .scope
                .as_ref()
                .is_some_and(|scope| self.denied_scopes.contains(scope));
        }
    }

    fn revoke(&mut self) {
        self.snapshot = None;
        for (_, grant) in self.grants.drain() {
            grant.revoke();
        }
    }

    fn apply_snapshot(&mut self, repository: Option<String>, snapshot: &Arc<CatalogSnapshot>) {
        let mut old_grants = std::mem::take(&mut self.grants);
        if let Some(repository) = repository {
            for view in &snapshot.items {
                let (Some(key), Some(version)) = (&view.version_key, &view.item.version) else {
                    continue;
                };
                let id = &view.item.id;
                let grant = match old_grants.remove(id) {
                    Some(grant) if grant.key == *key => grant,
                    previous => {
                        if let Some(grant) = previous {
                            grant.revoke();
                        }
                        AuthorizedAsset {
                            repository: repository.clone(),
                            version: version.clone(),
                            key: key.clone(),
                            valid: Arc::new(AtomicBool::new(true)),
                            local: None,
                        }
                    }
                };
                self.grants.insert(id.clone(), grant);
            }
        }
        for grant in old_grants.into_values() {
            grant.revoke();
        }
        self.checked_cache = true;
        self.snapshot = Some(Arc::clone(snapshot));
    }
}

#[derive(Debug, PartialEq)]
pub struct CatalogPage {
    pub items: Vec<CatalogItem>,
    pub cursor: Option<String>,
}

#[derive(Deserialize)]
struct NotionPage {
    object: String,
    results: Vec<Value>,
    has_more: bool,
    next_cursor: Option<String>,
    request_status: Option<Value>,
}

pub fn parse_query_page(body: &[u8]) -> Result<CatalogPage, serde_json::Error> {
    let page: NotionPage = serde_json::from_slice(body)?;
    if page.object != "list"
        || page
            .request_status
            .is_some_and(|status| status["type"] != "complete")
    {
        return Err(serde::de::Error::custom(
            "Notion query returned an incomplete result",
        ));
    }
    let cursor = if page.has_more {
        let cursor = page
            .next_cursor
            .filter(|value| !value.is_empty())
            .ok_or_else(|| serde::de::Error::custom("Notion omitted the pagination cursor"))?;
        Some(cursor)
    } else {
        None
    };
    let items = page.results.iter().filter_map(parse_item).collect();
    Ok(CatalogPage { items, cursor })
}

fn parse_item(row: &Value) -> Option<CatalogItem> {
    if row["object"] != "page"
        || ["archived", "is_archived", "in_trash"]
            .iter()
            .any(|key| row[key] == true)
    {
        return None;
    }

    let properties = row.get("properties")?.as_object()?;
    let property = |name| properties.get(name).unwrap_or(&Value::Null);
    let id = row["id"].as_str()?.to_owned();
    let name = rich_text(property("名称"), "title");
    if name.trim().is_empty() || id.is_empty() {
        return None;
    }
    let path = rich_text(property("GitHub 资产路径"), "rich_text");
    let commit_sha = rich_text(property("GitHub 提交 SHA"), "rich_text");
    Some(CatalogItem {
        id,
        name,
        kind: property("类型")["select"]["name"]
            .as_str()
            .unwrap_or("未分类")
            .into(),
        status: property("状态")["select"]["name"]
            .as_str()
            .unwrap_or("待整理")
            .into(),
        tags: options(property("标签")),
        technology: options(property("技术栈")),
        rating: property("个人评分")["number"].as_f64(),
        favorite: property("收藏")["checkbox"].as_bool().unwrap_or(false),
        notion_url: row["url"].as_str()?.into(),
        original_url: property("原始链接")["url"].as_str().map(str::to_owned),
        license: rich_text(property("授权"), "rich_text"),
        last_edited: row["last_edited_time"].as_str()?.into(),
        version: AssetVersion::checked(&path, &commit_sha),
    })
}

fn rich_text(property: &Value, key: &str) -> String {
    property[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|span| span["plain_text"].as_str())
        .collect()
}

fn options(property: &Value) -> Vec<String> {
    property["multi_select"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|option| option["name"].as_str().map(str::to_owned))
        .collect()
}

impl AssetVersion {
    pub fn checked(path: &str, commit_sha: &str) -> Option<Self> {
        let slug = path.strip_prefix("assets/")?;
        if !(1..=80).contains(&slug.len())
            || !slug
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        {
            return None;
        }
        if commit_sha.len() != 40 || !commit_sha.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        Some(Self {
            path: path.into(),
            commit_sha: commit_sha.to_ascii_lowercase(),
        })
    }
}

#[cfg(test)]
#[path = "../tests/cases/catalog.rs"]
mod tests;
