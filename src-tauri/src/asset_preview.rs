use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, RwLock,
    },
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
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::{
    net::TcpListener,
    sync::{Mutex, OnceCell},
};
use uuid::Uuid;

use crate::{catalog::AssetVersion, config, notion, preview_manifest};

const MAX_METADATA_BYTES: usize = 3 * 1024 * 1024;
const MAX_COVER_BYTES: usize = 2 * 1024 * 1024;
const MAX_CACHED_COVERS: usize = 64;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PreviewError {
    MissingConfig,
    MissingCredential,
    CredentialUnavailable,
    AccessDenied,
    MissingVersion,
    ConnectionFailed,
    InvalidAsset,
    ServerUnavailable,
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
    covers: RwLock<HashMap<String, String>>,
}

type ActivePreview = Arc<RwLock<Option<Preview>>>;

struct Preview {
    session: String,
    resources: HashMap<String, Resource>,
    policy: String,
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
            active.as_ref().is_some_and(|preview| {
                preview.session == session && preview.resources.contains_key(file)
            })
        })
    }

    pub async fn open(&self, version: AssetVersion) -> Result<PreviewTicket, PreviewError> {
        if !self.guard_ready.load(Ordering::Acquire) {
            return Err(PreviewError::ServerUnavailable);
        }
        let _opening = self.opening.lock().await;
        let repo = config::load()
            .assets_repository()
            .ok_or(PreviewError::MissingConfig)?;
        let token = credential()?;
        let client = notion::cloud_client().map_err(|_| PreviewError::ConnectionFailed)?;
        let port = *self.port.get_or_try_init(|| self.listen()).await?;
        *self
            .active
            .write()
            .map_err(|_| PreviewError::ServerUnavailable)? = None;

        let bytes =
            read_asset(client, &token, &repo, &version, "manifest.json", 256 * 1024).await?;
        let manifest = preview_manifest::decode(&bytes).map_err(|_| PreviewError::InvalidAsset)?;
        let mut resources = HashMap::new();
        for file in manifest.files {
            let mime = resource_mime(&file.path).ok_or(PreviewError::InvalidAsset)?;
            let bytes = read_asset(client, &token, &repo, &version, &file.path, file.bytes).await?;
            if bytes.len() != file.bytes
                || !format!("{:x}", Sha256::digest(&bytes)).eq_ignore_ascii_case(&file.sha256)
            {
                return Err(PreviewError::InvalidAsset);
            }
            resources.insert(file.path, Resource { mime, bytes });
        }

        let session = Uuid::new_v4().simple().to_string();
        let origin = format!("http://127.0.0.1:{port}/{session}/");
        let policy = preview_policy(&origin);
        let url = format!("{origin}{}", manifest.entry);
        *self
            .active
            .write()
            .map_err(|_| PreviewError::ServerUnavailable)? = Some(Preview {
            session: session.clone(),
            resources,
            policy,
        });
        Ok(PreviewTicket { url, session })
    }

    pub async fn load_cover(&self, version: AssetVersion) -> Result<String, PreviewError> {
        let key = format!("{}@{}", version.path, version.commit_sha);
        if let Ok(cache) = self.covers.read() {
            if let Some(cached) = cache.get(&key) {
                return Ok(cached.clone());
            }
        }
        let repo = config::load()
            .assets_repository()
            .ok_or(PreviewError::MissingConfig)?;
        let token = credential()?;
        let client = notion::cloud_client().map_err(|_| PreviewError::ConnectionFailed)?;
        let manifest_bytes =
            read_asset(client, &token, &repo, &version, "manifest.json", 256 * 1024).await?;
        let manifest =
            preview_manifest::decode(&manifest_bytes).map_err(|_| PreviewError::InvalidAsset)?;
        let cover_path = manifest.cover.as_deref().unwrap_or("cover.webp");
        let mime = cover_mime(cover_path).ok_or(PreviewError::InvalidAsset)?;
        let image_bytes =
            read_asset(client, &token, &repo, &version, cover_path, MAX_COVER_BYTES).await?;
        let data_url = format!("data:{mime};base64,{}", BASE64.encode(&image_bytes));
        if let Ok(mut cache) = self.covers.write() {
            if cache.len() >= MAX_CACHED_COVERS {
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
    let Some(preview) = active.as_ref().filter(|preview| preview.session == session) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(resource) = preview.resources.get(asset) else {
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

fn credential() -> Result<String, PreviewError> {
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
    repo: &str,
    version: &AssetVersion,
    file: &str,
    maximum: usize,
) -> Result<Bytes, PreviewError> {
    let repo_api = format!("https://api.github.com/repos/{repo}");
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
