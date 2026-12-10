use super::*;
use axum::{body::Bytes, http::HeaderMap, routing::post, Router};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

const FIRST_PAGE: &str =
    r#"{"object":"list","has_more":true,"next_cursor":"page-two","results":[]}"#;
const LAST_PAGE: &str = r#"{"object":"list","has_more":false,"results":[]}"#;

type Requests = Arc<Mutex<Vec<(Value, Instant)>>>;

async fn server(pages: Vec<(StatusCode, &'static str, Option<u64>)>) -> (String, Requests) {
    let requests = Requests::default();
    let seen = requests.clone();
    let pages = Arc::new(Mutex::new(VecDeque::from(pages)));
    let router = Router::new().route(
        "/query",
        post(move |body: Bytes| {
            let seen = seen.clone();
            let pages = pages.clone();
            async move {
                seen.lock()
                    .unwrap()
                    .push((serde_json::from_slice(&body).unwrap(), Instant::now()));
                let (status, body, retry_after) = pages.lock().unwrap().pop_front().unwrap();
                let mut headers = HeaderMap::new();
                if let Some(seconds) = retry_after {
                    headers.insert(header::RETRY_AFTER, seconds.into());
                }
                (status, headers, body)
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let address = listener.local_addr().unwrap();
    tauri::async_runtime::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (format!("http://{address}/query"), requests)
}

#[test]
fn a_failed_second_page_never_returns_the_first_page() {
    tauri::async_runtime::block_on(async {
        let unavailable = (StatusCode::SERVICE_UNAVAILABLE, "", None);
        let (endpoint, requests) = server(vec![
            (StatusCode::OK, FIRST_PAGE, None),
            unavailable,
            unavailable,
            unavailable,
        ])
        .await;
        let client = Client::builder().no_proxy().build().unwrap();
        let failure = query_catalog(
            &client,
            &endpoint,
            "local-test",
            Instant::now() + Duration::from_secs(4),
        )
        .await
        .unwrap_err();
        assert_eq!(failure.reason, CatalogError::ConnectionFailed);
        let requests = requests.lock().unwrap();
        assert_eq!(requests.len(), 4);
        assert!(requests[0].0.get("start_cursor").is_none());
        assert!(requests[1..]
            .iter()
            .all(|(query, _)| query["start_cursor"] == "page-two"));
    });
}

#[test]
fn rate_limited_requests_wait_for_retry_after_and_respect_the_total_deadline() {
    tauri::async_runtime::block_on(async {
        let limited = (StatusCode::TOO_MANY_REQUESTS, "", Some(1));
        let (endpoint, requests) = server(vec![limited, (StatusCode::OK, LAST_PAGE, None)]).await;
        let client = Client::builder().no_proxy().build().unwrap();
        let items = query_catalog(
            &client,
            &endpoint,
            "local-test",
            Instant::now() + Duration::from_secs(4),
        )
        .await
        .unwrap();
        assert!(items.is_empty());
        {
            let requests = requests.lock().unwrap();
            assert_eq!(requests.len(), 2);
            assert!(requests[1].1.duration_since(requests[0].1) >= Duration::from_secs(1));
        }

        let (endpoint, requests) =
            server(vec![(StatusCode::TOO_MANY_REQUESTS, "", Some(60))]).await;
        let failure = query_catalog(
            &client,
            &endpoint,
            "local-test",
            Instant::now() + Duration::from_secs(2),
        )
        .await
        .unwrap_err();
        assert_eq!(failure.reason, CatalogError::RateLimited);
        assert_eq!(requests.lock().unwrap().len(), 1);
    });
}

#[test]
fn revoked_permissions_and_repeated_cursors_are_not_retried() {
    tauri::async_runtime::block_on(async {
        let client = Client::builder().no_proxy().build().unwrap();
        let (endpoint, requests) = server(vec![(StatusCode::FORBIDDEN, "", None)]).await;
        let failure = query_catalog(
            &client,
            &endpoint,
            "local-test",
            Instant::now() + Duration::from_secs(2),
        )
        .await
        .unwrap_err();
        assert_eq!(failure.reason, CatalogError::AccessDenied);
        assert_eq!(requests.lock().unwrap().len(), 1);

        let first = (StatusCode::OK, FIRST_PAGE, None);
        let (endpoint, requests) = server(vec![first, first]).await;
        let failure = query_catalog(
            &client,
            &endpoint,
            "local-test",
            Instant::now() + Duration::from_secs(2),
        )
        .await
        .unwrap_err();
        assert_eq!(failure.stage, SyncStage::Pagination);
        assert_eq!(failure.reason, CatalogError::IncompleteResponse);
        assert_eq!(requests.lock().unwrap().len(), 2);
    });
}
