use std::{
    collections::HashSet,
    sync::OnceLock,
    time::{Duration, SystemTime},
};

use reqwest::{header, redirect::Policy, Client, StatusCode};
use serde::Serialize;
use serde_json::{json, Value};
use tokio::time::{sleep_until, timeout_at, Instant};

use crate::catalog::{parse_query_page, CatalogItem};

const NOTION_VERSION: &str = "2026-03-11";
const CREDENTIAL_TARGET: &str = "PersonalDesignStudio.Notion";
const MAX_PAGE_BYTES: usize = 4 * 1024 * 1024;
const MAX_CATALOG_BYTES: usize = 32 * 1024 * 1024;
const SYNC_TIMEOUT: Duration = Duration::from_secs(30);
const PAGE_ATTEMPTS: u32 = 3;
static CLIENT: OnceLock<Result<Client, reqwest::Error>> = OnceLock::new();

pub fn cloud_client() -> Result<&'static Client, CatalogError> {
    CLIENT
        .get_or_init(|| {
            Client::builder()
                .redirect(Policy::none())
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(15))
                .user_agent(concat!("PersonalDesignStudio/", env!("CARGO_PKG_VERSION")))
                .build()
        })
        .as_ref()
        .map_err(|_| CatalogError::ConnectionFailed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CatalogError {
    UntrustedWindow,
    MissingConfig,
    MissingCredential,
    CredentialUnavailable,
    InvalidCredential,
    AccessDenied,
    SourceUnavailable,
    RateLimited,
    ConnectionFailed,
    IncompleteResponse,
}

impl CatalogError {
    pub fn revokes_access(self) -> bool {
        matches!(
            self,
            Self::MissingCredential
                | Self::InvalidCredential
                | Self::AccessDenied
                | Self::SourceUnavailable
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncStage {
    Credential,
    Client,
    Request,
    Response,
    Pagination,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SyncFailure {
    pub reason: CatalogError,
    pub stage: SyncStage,
}

impl SyncFailure {
    fn new(reason: CatalogError, stage: SyncStage) -> Self {
        Self { reason, stage }
    }
}

pub type SyncResult = Result<Vec<CatalogItem>, SyncFailure>;

pub async fn load(source_id: String) -> SyncResult {
    let token = credential().map_err(|reason| SyncFailure::new(reason, SyncStage::Credential))?;
    let client = cloud_client().map_err(|reason| SyncFailure::new(reason, SyncStage::Client))?;
    let endpoint = format!("https://api.notion.com/v1/data_sources/{source_id}/query");
    query_catalog(client, &endpoint, &token, Instant::now() + SYNC_TIMEOUT).await
}

fn credential() -> Result<String, CatalogError> {
    let credential =
        keyring::Entry::new_with_target(CREDENTIAL_TARGET, "PersonalDesignStudio", "studio")
            .map_err(|_| CatalogError::CredentialUnavailable)?;
    let token = credential.get_password().map_err(|error| match error {
        keyring::Error::NoEntry => CatalogError::MissingCredential,
        _ => CatalogError::CredentialUnavailable,
    })?;
    if token.trim().is_empty() {
        return Err(CatalogError::MissingCredential);
    }
    Ok(token)
}

async fn query_catalog(
    client: &Client,
    endpoint: &str,
    token: &str,
    deadline: Instant,
) -> SyncResult {
    let mut items = Vec::new();
    let mut cursor = None;
    let mut seen = HashSet::new();
    let mut remaining_bytes = MAX_CATALOG_BYTES;

    loop {
        let mut query = json!({"page_size": 50});
        if let Some(cursor) = &cursor {
            query["start_cursor"] = json!(cursor);
        }
        let body = request_page(client, endpoint, token, &query, deadline).await?;
        remaining_bytes = remaining_bytes.checked_sub(body.len()).ok_or_else(|| {
            SyncFailure::new(CatalogError::IncompleteResponse, SyncStage::Pagination)
        })?;
        let page = parse_query_page(&body)
            .map_err(|_| SyncFailure::new(CatalogError::IncompleteResponse, SyncStage::Response))?;
        items.extend(page.items);
        match page.cursor {
            None => return Ok(items),
            Some(next) if seen.insert(next.clone()) => cursor = Some(next),
            Some(_) => {
                return Err(SyncFailure::new(
                    CatalogError::IncompleteResponse,
                    SyncStage::Pagination,
                ))
            }
        }
    }
}

struct PageFailure {
    failure: SyncFailure,
    can_retry: bool,
    retry_after: Option<Duration>,
}

impl PageFailure {
    fn retry(reason: CatalogError, stage: SyncStage, retry_after: Option<Duration>) -> Self {
        Self {
            failure: SyncFailure::new(reason, stage),
            can_retry: true,
            retry_after,
        }
    }

    fn stop(reason: CatalogError, stage: SyncStage) -> Self {
        Self {
            failure: SyncFailure::new(reason, stage),
            can_retry: false,
            retry_after: None,
        }
    }
}

async fn request_page(
    client: &Client,
    endpoint: &str,
    token: &str,
    query: &Value,
    deadline: Instant,
) -> Result<Vec<u8>, SyncFailure> {
    for attempt in 1..=PAGE_ATTEMPTS {
        let PageFailure {
            failure,
            can_retry,
            retry_after,
        } = match fetch_page(client, endpoint, token, query, deadline).await {
            Ok(body) => return Ok(body),
            Err(error) => error,
        };
        if !can_retry || attempt == PAGE_ATTEMPTS {
            return Err(failure);
        }
        let delay =
            retry_after.unwrap_or_else(|| Duration::from_millis(250 * 2_u64.pow(attempt - 1)));
        let wake = Instant::now()
            .checked_add(delay)
            .filter(|time| *time < deadline);
        match wake {
            Some(time) => sleep_until(time).await,
            None => return Err(failure),
        }
    }
    unreachable!("every page request returns by its final attempt")
}

async fn fetch_page(
    client: &Client,
    endpoint: &str,
    token: &str,
    query: &Value,
    deadline: Instant,
) -> Result<Vec<u8>, PageFailure> {
    let request = client
        .post(endpoint)
        .header("Notion-Version", NOTION_VERSION)
        .bearer_auth(token)
        .json(query);
    let mut response = timeout_at(deadline, request.send())
        .await
        .map_err(|_| PageFailure::stop(CatalogError::ConnectionFailed, SyncStage::Request))?
        .map_err(|_| {
            PageFailure::retry(CatalogError::ConnectionFailed, SyncStage::Request, None)
        })?;
    let reason = match response.status() {
        StatusCode::OK => None,
        StatusCode::UNAUTHORIZED => Some(CatalogError::InvalidCredential),
        StatusCode::FORBIDDEN => Some(CatalogError::AccessDenied),
        StatusCode::NOT_FOUND => Some(CatalogError::SourceUnavailable),
        StatusCode::TOO_MANY_REQUESTS => {
            let wait = response
                .headers()
                .get(header::RETRY_AFTER)
                .and_then(retry_after);
            return Err(PageFailure::retry(
                CatalogError::RateLimited,
                SyncStage::Response,
                wait,
            ));
        }
        status if status.is_server_error() || status == StatusCode::REQUEST_TIMEOUT => {
            return Err(PageFailure::retry(
                CatalogError::ConnectionFailed,
                SyncStage::Response,
                None,
            ));
        }
        _ => Some(CatalogError::IncompleteResponse),
    };
    if let Some(reason) = reason {
        return Err(PageFailure::stop(reason, SyncStage::Response));
    }

    let mut body = Vec::new();
    while let Some(chunk) = timeout_at(deadline, response.chunk())
        .await
        .map_err(|_| PageFailure::stop(CatalogError::ConnectionFailed, SyncStage::Response))?
        .map_err(|_| {
            PageFailure::retry(CatalogError::ConnectionFailed, SyncStage::Response, None)
        })?
    {
        if chunk.len() > MAX_PAGE_BYTES - body.len() {
            return Err(PageFailure::stop(
                CatalogError::IncompleteResponse,
                SyncStage::Response,
            ));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn retry_after(value: &header::HeaderValue) -> Option<Duration> {
    let value = value.to_str().ok()?.trim();
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(Duration::from_secs(seconds));
    }
    let time = httpdate::parse_http_date(value).ok()?;
    Some(time.duration_since(SystemTime::now()).unwrap_or_default())
}

#[cfg(test)]
#[path = "../tests/cases/notion.rs"]
mod tests;
