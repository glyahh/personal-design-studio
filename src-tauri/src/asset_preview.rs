use std::{
    collections::{BTreeMap, HashMap},
    future::Future,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, RwLock,
    },
    time::Duration,
};

use axum::{
    body::{Body, Bytes},
    extract::State,
    http::{header, HeaderValue, StatusCode, Uri},
    middleware,
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use futures_util::{stream, StreamExt, TryStreamExt};
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::{
    net::TcpListener,
    sync::{watch, Mutex, OnceCell},
    time::{timeout_at, Instant},
};
use uuid::Uuid;

use crate::{
    catalog::AuthorizedAsset,
    notion,
    preview_manifest::{self, PreviewFile, PreviewManifest},
};

pub use preview_manifest::VariantSummary;

const MAX_MANIFEST_BYTES: usize = 256 * 1024;
const MAX_METADATA_BYTES: usize = 3 * 1024 * 1024;
const MAX_COVER_BYTES: usize = 2 * 1024 * 1024;
const MAX_CACHED_VERSIONS: usize = 64;
const MAX_WARMED_PREVIEWS: usize = 2;
const MAX_WARMED_BYTES: usize = 4 * 1024 * 1024;
const CONCURRENT_RESOURCE_READS: usize = 12;
const OPEN_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PreviewError {
    MissingCredential,
    CredentialUnavailable,
    AccessDenied,
    MissingVersion,
    ConnectionFailed,
    InvalidAsset,
    ServerUnavailable,
    BundleUnavailable,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PrepareStatus {
    Ready,
    Busy,
    Unavailable,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewTicket {
    pub url: String,
    pub session: String,
}

#[derive(Default)]
pub struct PreviewServer {
    port: OnceCell<u16>,
    guard_ready: AtomicBool,
    opening: Mutex<()>,
    active: ActivePreview,
    warmed: RwLock<Vec<WarmedPreview>>,
    manifests: RwLock<HashMap<String, ManifestCacheEntry>>,
    covers: RwLock<HashMap<String, String>>,
}

type ActivePreview = Arc<RwLock<Option<Preview>>>;

struct Preview {
    grant: AuthorizedAsset,
    session: String,
    bundle: Arc<PreviewBundle>,
    policy: String,
}

impl Preview {
    fn resource(&self, session: &str, path: &str) -> Option<&Resource> {
        if self.session == session && self.grant.is_valid() {
            self.bundle.resources.get(path)
        } else {
            None
        }
    }
}

struct PreviewBundle {
    manifest: Arc<PreviewManifest>,
    resources: HashMap<String, Resource>,
}

struct ManifestCacheEntry {
    grant: AuthorizedAsset,
    manifest: Arc<OnceCell<Arc<PreviewManifest>>>,
}

struct WarmedPreview {
    grant: AuthorizedAsset,
    bundle: BundleReceiver,
}

type BundleReceiver = watch::Receiver<Option<Arc<PreviewBundle>>>;

enum Preparation {
    Load(watch::Sender<Option<Arc<PreviewBundle>>>),
    Wait(BundleReceiver),
}

struct Resource {
    mime: &'static str,
    bytes: Bytes,
}

#[derive(Deserialize)]
struct GitHubFile {
    #[serde(rename = "type")]
    kind: String,
    path: String,
    sha: String,
    size: usize,
    encoding: String,
    content: Option<String>,
}

pub type Package = BTreeMap<String, String>;

pub fn read_package(path: &std::path::Path, hash: &str) -> Result<Package, PreviewError> {
    if std::fs::metadata(path)
        .map_err(|_| PreviewError::MissingVersion)?
        .len()
        > 192 * 1024 * 1024
    {
        return Err(PreviewError::InvalidAsset);
    }
    let bytes = std::fs::read(path).map_err(|_| PreviewError::MissingVersion)?;
    if format!("{:x}", Sha256::digest(&bytes)) != hash {
        return Err(PreviewError::InvalidAsset);
    }
    serde_json::from_slice(&bytes).map_err(|_| PreviewError::InvalidAsset)
}

pub fn file_bytes(files: &Package, name: &str, maximum: usize) -> Result<Bytes, PreviewError> {
    let data = files.get(name).ok_or(PreviewError::MissingVersion)?;
    if data.len() > maximum.div_ceil(3) * 4 {
        return Err(PreviewError::InvalidAsset);
    }
    let bytes = BASE64
        .decode(data)
        .map_err(|_| PreviewError::InvalidAsset)?;
    if bytes.len() > maximum {
        return Err(PreviewError::InvalidAsset);
    }
    Ok(Bytes::from(bytes))
}

pub fn validate_package(files: &Package) -> Result<PreviewManifest, PreviewError> {
    let manifest =
        preview_manifest::decode(&file_bytes(files, "manifest.json", MAX_MANIFEST_BYTES)?)
            .map_err(|_| PreviewError::InvalidAsset)?;
    for file in &manifest.files {
        resource_mime(&file.path).ok_or(PreviewError::InvalidAsset)?;
        check_integrity(file, &file_bytes(files, &file.path, file.bytes)?)?;
    }
    for variant in &manifest.variants {
        let f = &variant.snippet;
        let data = file_bytes(files, &f.path, f.bytes)?;
        check_integrity(f, &data)?;
        std::str::from_utf8(&data).map_err(|_| PreviewError::InvalidAsset)?;
    }
    if let Some(path) = manifest.cover.as_deref() {
        cover_mime(path).ok_or(PreviewError::InvalidAsset)?;
        file_bytes(files, path, MAX_COVER_BYTES)?;
    }
    Ok(manifest)
}

enum AssetSource<'a> {
    Local(Package),
    Remote {
        grant: &'a AuthorizedAsset,
        client: &'static Client,
        token: String,
    },
}
impl<'a> AssetSource<'a> {
    async fn new(grant: &'a AuthorizedAsset) -> Result<Self, PreviewError> {
        ensure_authorized(grant)?;
        if let Some(path) = grant.local.clone() {
            let hash = grant.version.commit_sha.clone();
            return tauri::async_runtime::spawn_blocking(move || read_package(&path, &hash))
                .await
                .map_err(|_| PreviewError::ServerUnavailable)?
                .map(Self::Local);
        }
        let token = tauri::async_runtime::spawn_blocking(credential)
            .await
            .map_err(|_| PreviewError::CredentialUnavailable)??;
        let client = notion::cloud_client().map_err(|_| PreviewError::ConnectionFailed)?;
        Ok(Self::Remote {
            grant,
            client,
            token,
        })
    }

    async fn read(&self, file: &str, maximum: usize) -> Result<Bytes, PreviewError> {
        match self {
            Self::Local(files) => file_bytes(files, file, maximum),
            Self::Remote {
                grant,
                client,
                token,
            } => read_asset(client, token, grant, file, maximum).await,
        }
    }

    async fn manifest(&self) -> Result<PreviewManifest, PreviewError> {
        let bytes = self.read("manifest.json", MAX_MANIFEST_BYTES).await?;
        preview_manifest::decode(&bytes).map_err(|_| PreviewError::InvalidAsset)
    }

    async fn read_verified(&self, file: &PreviewFile) -> Result<Bytes, PreviewError> {
        let bytes = self.read(&file.path, file.bytes).await?;
        check_integrity(file, &bytes)?;
        Ok(bytes)
    }

    async fn bundle(
        &self,
        manifest: Arc<PreviewManifest>,
    ) -> Result<Arc<PreviewBundle>, PreviewError> {
        let resources = stream::iter(manifest.files.clone())
            .map(|file| async move {
                let mime = resource_mime(&file.path).ok_or(PreviewError::InvalidAsset)?;
                let bytes = self.read_verified(&file).await?;
                Ok((file.path, Resource { mime, bytes }))
            })
            .buffer_unordered(CONCURRENT_RESOURCE_READS)
            .try_collect()
            .await?;
        Ok(Arc::new(PreviewBundle {
            manifest,
            resources,
        }))
    }
}

pub async fn download_package(grant: AuthorizedAsset) -> Result<Package, PreviewError> {
    let source = AssetSource::new(&grant).await?;
    let json = source.read("manifest.json", MAX_MANIFEST_BYTES).await?;
    let manifest = preview_manifest::decode(&json).map_err(|_| PreviewError::InvalidAsset)?;
    let raw: serde_json::Value =
        serde_json::from_slice(&json).map_err(|_| PreviewError::InvalidAsset)?;
    let mut requests = BTreeMap::new();
    for f in manifest
        .files
        .iter()
        .chain(manifest.variants.iter().map(|v| &v.snippet))
    {
        requests.insert(f.path.clone(), f.bytes);
    }
    if let Some(path) = manifest.cover.as_ref() {
        requests.insert(path.clone(), MAX_COVER_BYTES);
    }
    if let Some(sources) = raw["source"].as_array() {
        for file in sources.iter().filter_map(|v| v.as_str()) {
            if file.starts_with("src/") && valid_member(file) {
                requests.entry(file.into()).or_insert(4 * 1024 * 1024);
            }
        }
    }
    if let Some(license) = raw["license"].as_str().filter(|p| valid_member(p)) {
        requests.insert(license.into(), 256 * 1024);
    }
    if requests.len() > 1024 {
        return Err(PreviewError::InvalidAsset);
    }
    let mut files: Package = stream::iter(requests)
        .map(|(path, max)| {
            let source = &source;
            async move {
                let bytes = source.read(&path, max).await?;
                Ok::<_, PreviewError>((path, BASE64.encode(bytes)))
            }
        })
        .buffer_unordered(6)
        .try_collect()
        .await?;
    if manifest.cover.is_none() {
        if let Ok(bytes) = source.read("cover.webp", MAX_COVER_BYTES).await {
            files.insert("cover.webp".into(), BASE64.encode(bytes));
        }
    }
    ensure_authorized(&grant)?;
    files.insert("manifest.json".into(), BASE64.encode(json));
    validate_package(&files)?;
    Ok(files)
}

pub fn valid_member(path: &str) -> bool {
    path.len() <= 255
        && path.split('/').all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
        })
}

impl PreviewServer {
    pub fn mark_guard_ready(&self) {
        self.guard_ready.store(true, Ordering::Release);
    }

    pub fn permits_url(&self, url: &Url) -> bool {
        if url.scheme() != "http"
            || url.host_str() != Some("127.0.0.1")
            || url.port() != self.port.get().copied()
            || url.query().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return false;
        }
        let Some((session, file)) = url
            .path()
            .strip_prefix('/')
            .and_then(|path| path.split_once('/'))
        else {
            return false;
        };
        self.active.read().is_ok_and(|active| {
            active
                .as_ref()
                .is_some_and(|preview| preview.resource(session, file).is_some())
        })
    }

    pub async fn prepare(&self, grant: AuthorizedAsset) -> Result<PrepareStatus, PreviewError> {
        ensure_authorized(&grant)?;
        let deadline = Instant::now() + OPEN_TIMEOUT;
        let preparation = {
            let mut warmed = self
                .warmed
                .write()
                .map_err(|_| PreviewError::ServerUnavailable)?;
            warmed.retain(|current| {
                current.bundle.has_changed().is_ok()
                    || (current.grant.is_valid() && current.bundle.borrow().is_some())
            });
            if let Some(current) = warmed
                .iter()
                .find(|current| same_version(&current.grant, &grant))
            {
                Preparation::Wait(current.bundle.clone())
            } else {
                if warmed.len() >= MAX_WARMED_PREVIEWS {
                    let Some(index) = warmed
                        .iter()
                        .position(|current| current.bundle.has_changed().is_err())
                    else {
                        return Ok(PrepareStatus::Busy);
                    };
                    warmed.remove(index);
                }
                let (sender, bundle) = watch::channel(None);
                warmed.push(WarmedPreview {
                    grant: grant.clone(),
                    bundle,
                });
                Preparation::Load(sender)
            }
        };

        timeout_at(deadline, async {
            let status = match preparation {
                Preparation::Load(sender) => {
                    let source = AssetSource::new(&grant).await?;
                    let manifest = self.load_manifest(&grant, || source.manifest()).await?;
                    if manifest.files.iter().map(|file| file.bytes).sum::<usize>()
                        > MAX_WARMED_BYTES
                    {
                        return Ok(if grant.local.is_some() {
                            PrepareStatus::Ready
                        } else {
                            PrepareStatus::Unavailable
                        });
                    }
                    let bundle = source.bundle(manifest).await?;
                    ensure_authorized(&grant)?;
                    sender.send_replace(Some(bundle));
                    PrepareStatus::Ready
                }
                Preparation::Wait(mut receiver) => {
                    if receiver.wait_for(Option::is_some).await.is_ok() {
                        PrepareStatus::Ready
                    } else {
                        PrepareStatus::Unavailable
                    }
                }
            };
            ensure_authorized(&grant)?;
            Ok(status)
        })
        .await
        .map_err(|_| PreviewError::ConnectionFailed)?
    }

    fn warmed_receiver(
        &self,
        grant: &AuthorizedAsset,
    ) -> Result<Option<BundleReceiver>, PreviewError> {
        let warmed = self
            .warmed
            .read()
            .map_err(|_| PreviewError::ServerUnavailable)?;
        Ok(warmed
            .iter()
            .find(|warmed| same_version(&warmed.grant, grant))
            .map(|warmed| warmed.bundle.clone()))
    }

    pub async fn open(
        &self,
        grant: AuthorizedAsset,
        variant_id: Option<&str>,
        warmed_only: bool,
    ) -> Result<PreviewTicket, PreviewError> {
        if !self.guard_ready.load(Ordering::Acquire) {
            return Err(PreviewError::ServerUnavailable);
        }
        let deadline = Instant::now() + OPEN_TIMEOUT;
        timeout_at(
            deadline,
            self.open_with_deadline(
                grant.clone(),
                variant_id,
                warmed_only && grant.local.is_none(),
                deadline,
            ),
        )
        .await
        .map_err(|_| PreviewError::ConnectionFailed)?
    }

    async fn open_with_deadline(
        &self,
        grant: AuthorizedAsset,
        variant_id: Option<&str>,
        warmed_only: bool,
        deadline: Instant,
    ) -> Result<PreviewTicket, PreviewError> {
        let _opening = self.opening.lock().await;
        ensure_authorized(&grant)?;
        let port = *self.port.get_or_try_init(|| self.listen()).await?;
        {
            let mut active = self
                .active
                .write()
                .map_err(|_| PreviewError::ServerUnavailable)?;
            ensure_open(&grant, deadline)?;
            if let Some(preview) = active
                .as_mut()
                .filter(|preview| same_version(&preview.grant, &grant))
            {
                let entry = preview_entry(&preview.bundle.manifest, variant_id)?;
                let (ticket, policy) = new_ticket(port, entry);
                preview.session = ticket.session.clone();
                preview.policy = policy;
                preview.grant = grant;
                return Ok(ticket);
            }
            if !warmed_only {
                *active = None;
            }
        }

        let warmed = match self.warmed_receiver(&grant)? {
            Some(receiver) if warmed_only => receiver.borrow().clone(),
            Some(mut receiver) => receiver
                .wait_for(Option::is_some)
                .await
                .ok()
                .and_then(|bundle| bundle.clone()),
            None => None,
        };
        let bundle = match warmed {
            Some(bundle) => bundle,
            None if warmed_only => return Err(PreviewError::BundleUnavailable),
            None => {
                let source = AssetSource::new(&grant).await?;
                let manifest = self.load_manifest(&grant, || source.manifest()).await?;
                preview_entry(&manifest, variant_id)?;
                source.bundle(manifest).await?
            }
        };
        let entry = preview_entry(&bundle.manifest, variant_id)?;

        let (ticket, policy) = new_ticket(port, entry);
        let mut active = self
            .active
            .write()
            .map_err(|_| PreviewError::ServerUnavailable)?;
        ensure_open(&grant, deadline)?;
        *active = Some(Preview {
            grant,
            session: ticket.session.clone(),
            bundle,
            policy,
        });
        Ok(ticket)
    }

    pub async fn describe(
        &self,
        grant: AuthorizedAsset,
    ) -> Result<Vec<VariantSummary>, PreviewError> {
        let manifest = self
            .load_manifest(&grant, || async {
                AssetSource::new(&grant).await?.manifest().await
            })
            .await?;
        Ok(manifest
            .variants
            .iter()
            .map(|variant| variant.summary.clone())
            .collect())
    }

    pub async fn read_variant_snippet(
        &self,
        grant: AuthorizedAsset,
        variant_id: &str,
    ) -> Result<String, PreviewError> {
        let source = AssetSource::new(&grant).await?;
        let manifest = self.load_manifest(&grant, || source.manifest()).await?;
        let variant = manifest
            .variant(variant_id)
            .ok_or(PreviewError::InvalidAsset)?;
        let bytes = source.read_verified(&variant.snippet).await?;
        let text = String::from_utf8(bytes.to_vec()).map_err(|_| PreviewError::InvalidAsset)?;
        ensure_authorized(&grant)?;
        Ok(text)
    }

    async fn load_manifest<F>(
        &self,
        grant: &AuthorizedAsset,
        load: impl FnOnce() -> F,
    ) -> Result<Arc<PreviewManifest>, PreviewError>
    where
        F: Future<Output = Result<PreviewManifest, PreviewError>>,
    {
        if let Some(manifest) = self.cached_manifest(grant)? {
            ensure_authorized(grant)?;
            return Ok(manifest);
        }
        let key = version_cache_key(grant);
        let manifest = {
            let mut cache = self
                .manifests
                .write()
                .map_err(|_| PreviewError::ServerUnavailable)?;
            if let Some(entry) = cache.get(&key).filter(|entry| entry.grant.is_valid()) {
                entry.manifest.clone()
            } else {
                cache.remove(&key);
                if cache.len() >= MAX_CACHED_VERSIONS {
                    cache.retain(|_, entry| Arc::strong_count(&entry.manifest) > 1);
                }
                let manifest = Arc::new(OnceCell::new());
                if cache.len() < MAX_CACHED_VERSIONS {
                    cache.insert(
                        key,
                        ManifestCacheEntry {
                            grant: grant.clone(),
                            manifest: manifest.clone(),
                        },
                    );
                }
                manifest
            }
        };
        let manifest = manifest
            .get_or_try_init(|| async {
                ensure_authorized(grant)?;
                let manifest = load().await?;
                ensure_authorized(grant)?;
                Ok(Arc::new(manifest))
            })
            .await?;
        ensure_authorized(grant)?;
        Ok(manifest.clone())
    }

    fn cached_manifest(
        &self,
        grant: &AuthorizedAsset,
    ) -> Result<Option<Arc<PreviewManifest>>, PreviewError> {
        ensure_authorized(grant)?;
        let active = self
            .active
            .read()
            .map_err(|_| PreviewError::ServerUnavailable)?;
        let manifest = active
            .as_ref()
            .filter(|preview| same_version(&preview.grant, grant))
            .map(|preview| preview.bundle.manifest.clone());
        drop(active);
        if manifest.is_some() {
            return Ok(manifest);
        }
        Ok(self.warmed_receiver(grant)?.and_then(|receiver| {
            receiver
                .borrow()
                .as_ref()
                .map(|bundle| bundle.manifest.clone())
        }))
    }

    pub async fn load_cover(&self, grant: AuthorizedAsset) -> Result<String, PreviewError> {
        ensure_authorized(&grant)?;
        let key = version_cache_key(&grant);
        if let Ok(cache) = self.covers.read() {
            if let Some(cached) = cache.get(&key) {
                ensure_authorized(&grant)?;
                return Ok(cached.clone());
            }
        }
        let source = AssetSource::new(&grant).await?;
        let manifest = self.load_manifest(&grant, || source.manifest()).await?;
        let cover_path = manifest.cover.as_deref().unwrap_or("cover.webp");
        let mime = cover_mime(cover_path).ok_or(PreviewError::InvalidAsset)?;
        let image_bytes = source.read(cover_path, MAX_COVER_BYTES).await?;
        let data_url = format!("data:{mime};base64,{}", BASE64.encode(&image_bytes));
        ensure_authorized(&grant)?;
        if let Ok(mut cache) = self.covers.write() {
            if cache.len() >= MAX_CACHED_VERSIONS {
                cache.clear();
            }
            cache.insert(key, data_url.clone());
        }
        Ok(data_url)
    }

    pub fn close(&self, session: &str) {
        if let Ok(mut active) = self.active.write() {
            if active
                .as_ref()
                .is_some_and(|preview| preview.session == session)
            {
                *active = None;
            }
        }
    }

    async fn listen(&self) -> Result<u16, PreviewError> {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|_| PreviewError::ServerUnavailable)?;
        let port = listener
            .local_addr()
            .map_err(|_| PreviewError::ServerUnavailable)?
            .port();
        let router = Router::new()
            .route("/{session}/{*asset}", get(serve))
            .layer(middleware::map_response(no_store))
            .with_state(self.active.clone());
        tauri::async_runtime::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        Ok(port)
    }
}

fn version_cache_key(grant: &AuthorizedAsset) -> String {
    format!(
        "{}/{}@{}",
        grant.repository, grant.version.path, grant.version.commit_sha
    )
}

fn same_version(current: &AuthorizedAsset, next: &AuthorizedAsset) -> bool {
    current.is_valid() && current.repository == next.repository && current.version == next.version
}

fn ensure_authorized(grant: &AuthorizedAsset) -> Result<(), PreviewError> {
    if grant.is_valid() {
        Ok(())
    } else {
        Err(PreviewError::AccessDenied)
    }
}

fn ensure_open(grant: &AuthorizedAsset, deadline: Instant) -> Result<(), PreviewError> {
    if Instant::now() >= deadline {
        return Err(PreviewError::ConnectionFailed);
    }
    ensure_authorized(grant)
}

fn preview_entry<'a>(
    manifest: &'a PreviewManifest,
    variant_id: Option<&str>,
) -> Result<&'a str, PreviewError> {
    match variant_id {
        None => Ok(&manifest.entry),
        Some(id) => manifest
            .variant(id)
            .map(|variant| variant.entry.as_str())
            .ok_or(PreviewError::InvalidAsset),
    }
}

fn new_ticket(port: u16, entry: &str) -> (PreviewTicket, String) {
    let session = Uuid::new_v4().simple().to_string();
    let origin = format!("http://127.0.0.1:{port}/{session}/");
    let url = format!("{origin}{entry}");
    (PreviewTicket { url, session }, preview_policy(&origin))
}

fn check_integrity(file: &PreviewFile, bytes: &[u8]) -> Result<(), PreviewError> {
    if bytes.len() != file.bytes
        || !format!("{:x}", Sha256::digest(bytes)).eq_ignore_ascii_case(&file.sha256)
    {
        return Err(PreviewError::InvalidAsset);
    }
    Ok(())
}

async fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn serve(State(active): State<ActivePreview>, uri: Uri) -> Response {
    if uri.query().is_some() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some((session, asset)) = uri
        .path()
        .strip_prefix('/')
        .and_then(|path| path.split_once('/'))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(active) = active.read() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Some(preview) = active.as_ref() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(resource) = preview.resource(session, asset) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    Response::builder()
        .header(header::CONTENT_TYPE, resource.mime)
        .header(header::CONTENT_SECURITY_POLICY, &preview.policy)
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "null")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::REFERRER_POLICY, "no-referrer")
        .header("permissions-policy", "camera=(), microphone=(), geolocation=(), clipboard-read=(), clipboard-write=(), payment=(), usb=(), serial=()")
        .body(Body::from(resource.bytes.clone()))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

pub(crate) fn credential() -> Result<String, PreviewError> {
    let entry = keyring::Entry::new_with_target(
        "PersonalDesignStudio.GitHub",
        "PersonalDesignStudio",
        "studio",
    )
    .map_err(|_| PreviewError::CredentialUnavailable)?;
    let token = entry.get_password().map_err(|error| match error {
        keyring::Error::NoEntry => PreviewError::MissingCredential,
        _ => PreviewError::CredentialUnavailable,
    })?;
    if token.trim().is_empty() {
        return Err(PreviewError::MissingCredential);
    }
    Ok(token)
}

async fn read_asset(
    client: &Client,
    token: &str,
    grant: &AuthorizedAsset,
    file: &str,
    maximum: usize,
) -> Result<Bytes, PreviewError> {
    ensure_authorized(grant)?;
    let repo_api = format!("https://api.github.com/repos/{}", grant.repository);
    let version = &grant.version;
    let path = format!("{}/{}", version.path, file);
    let mut endpoint =
        Url::parse(&format!("{repo_api}/contents/")).map_err(|_| PreviewError::InvalidAsset)?;
    endpoint
        .path_segments_mut()
        .map_err(|_| PreviewError::InvalidAsset)?
        .pop_if_empty()
        .extend(path.split('/'));
    endpoint
        .query_pairs_mut()
        .append_pair("ref", &version.commit_sha);
    let response = client
        .get(endpoint)
        .bearer_auth(token)
        .header("X-GitHub-Api-Version", "2022-11-28")
        .header(header::ACCEPT, "application/vnd.github.object+json")
        .send()
        .await
        .map_err(|_| PreviewError::ConnectionFailed)?;
    let metadata = read_body(response, MAX_METADATA_BYTES).await?;
    let metadata: GitHubFile =
        serde_json::from_slice(&metadata).map_err(|_| PreviewError::InvalidAsset)?;
    if metadata.kind != "file" || metadata.path != path || metadata.size > maximum {
        return Err(PreviewError::InvalidAsset);
    }
    let bytes = match (metadata.encoding.as_str(), metadata.content) {
        ("base64", Some(content)) => BASE64
            .decode(content.replace('\n', ""))
            .map(Bytes::from)
            .map_err(|_| PreviewError::InvalidAsset)?,
        ("none", _)
            if metadata.sha.len() == 40
                && metadata.sha.bytes().all(|byte| byte.is_ascii_hexdigit()) =>
        {
            ensure_authorized(grant)?;
            let response = client
                .get(format!("{repo_api}/git/blobs/{}", metadata.sha))
                .bearer_auth(token)
                .header(header::ACCEPT, "application/vnd.github.raw+json")
                .header("X-GitHub-Api-Version", "2022-11-28")
                .send()
                .await
                .map_err(|_| PreviewError::ConnectionFailed)?;
            read_body(response, maximum).await?
        }
        _ => return Err(PreviewError::InvalidAsset),
    };
    if bytes.len() != metadata.size {
        return Err(PreviewError::InvalidAsset);
    }
    ensure_authorized(grant)?;
    Ok(bytes)
}

async fn read_body(mut response: reqwest::Response, maximum: usize) -> Result<Bytes, PreviewError> {
    match response.status() {
        StatusCode::OK => {}
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => return Err(PreviewError::AccessDenied),
        StatusCode::NOT_FOUND => return Err(PreviewError::MissingVersion),
        _ => return Err(PreviewError::ConnectionFailed),
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| PreviewError::ConnectionFailed)?
    {
        if chunk.len() > maximum - bytes.len() {
            return Err(PreviewError::InvalidAsset);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(Bytes::from(bytes))
}

fn preview_policy(origin: &str) -> String {
    let dev_parent = if cfg!(debug_assertions) {
        " http://127.0.0.1:1420"
    } else {
        ""
    };
    format!("sandbox allow-scripts; default-src 'none'; script-src {origin}; style-src {origin}; style-src-attr 'unsafe-inline'; img-src {origin} data:; font-src {origin}; media-src {origin}; connect-src 'none'; worker-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'; frame-src 'none'; frame-ancestors http://tauri.localhost https://tauri.localhost{dev_parent}; webrtc 'block'")
}

fn cover_mime(path: &str) -> Option<&'static str> {
    Some(match path.rsplit_once('.')?.1 {
        "webp" => "image/webp",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "avif" => "image/avif",
        "svg" => "image/svg+xml",
        _ => return None,
    })
}

fn resource_mime(path: &str) -> Option<&'static str> {
    Some(match path.rsplit_once('.')?.1 {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpeg" | "jpg" => "image/jpeg",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "glb" => "model/gltf-binary",
        _ => return None,
    })
}

#[cfg(test)]
#[path = "../tests/cases/asset_preview.rs"]
mod tests;
