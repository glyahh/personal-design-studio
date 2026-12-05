use std::{collections::HashSet, sync::OnceLock, time::Duration};

use reqwest::{redirect::Policy, Client, StatusCode};
use serde::Serialize;
use serde_json::json;

use crate::{
    catalog::{parse_query_page, CatalogItem},
    config,
};

const NOTION_VERSION: &str = "2026-03-11";
const CREDENTIAL_TARGET: &str = "PersonalDesignStudio.Notion";
const MAX_PAGE_BYTES: usize = 4 * 1024 * 1024;
static CLIENT: OnceLock<Result<Client, reqwest::Error>> = OnceLock::new();

pub fn cloud_client() -> Result<&'static Client, CatalogError> {
    CLIENT
        .get_or_init(|| {
            Client::builder()
                .redirect(Policy::none())
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(15))
                .user_agent("PersonalDesignStudio/0.1.0")
                .build()
        })
        .as_ref()
        .map_err(|_| CatalogError::ConnectionFailed)
}

#[derive(Debug, Serialize)]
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

pub async fn load() -> Result<Vec<CatalogItem>, CatalogError> {
    let source_id = config::load()
        .notion_data_source_id()
        .ok_or(CatalogError::MissingConfig)?;
    let endpoint = format!("https://api.notion.com/v1/data_sources/{source_id}/query");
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

    let client = cloud_client()?;
    let mut items = Vec::new();
    let mut cursor = None;
    let mut seen = HashSet::new();

    loop {
        let mut query = json!({"page_size": 50});
        if let Some(cursor) = &cursor {
            query["start_cursor"] = json!(cursor);
        }
        let mut response = client
            .post(&endpoint)
            .header("Notion-Version", NOTION_VERSION)
            .bearer_auth(&token)
            .json(&query)
            .send()
            .await
            .map_err(|_| CatalogError::ConnectionFailed)?;
        match response.status() {
            StatusCode::OK => {}
            StatusCode::UNAUTHORIZED => return Err(CatalogError::InvalidCredential),
            StatusCode::FORBIDDEN => return Err(CatalogError::AccessDenied),
            StatusCode::NOT_FOUND => return Err(CatalogError::SourceUnavailable),
            StatusCode::TOO_MANY_REQUESTS => return Err(CatalogError::RateLimited),
            _ => return Err(CatalogError::ConnectionFailed),
        }

        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| CatalogError::ConnectionFailed)?
        {
            if chunk.len() > MAX_PAGE_BYTES - body.len() {
                return Err(CatalogError::IncompleteResponse);
            }
            body.extend_from_slice(&chunk);
        }

        let page = parse_query_page(&body).map_err(|_| CatalogError::IncompleteResponse)?;
        items.extend(page.items);
        match page.cursor {
            None => return Ok(items),
            Some(next) if seen.insert(next.clone()) => cursor = Some(next),
            Some(_) => return Err(CatalogError::IncompleteResponse),
        }
    }
}
