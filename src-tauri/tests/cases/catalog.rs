use super::*;
use serde_json::{json, Value};

const COMMIT_SHA: &str = "1234567890abcdef1234567890abcdef12345678";

fn item(id: &str, path: &str, sha: &str) -> Value {
    json!({
        "object": "page",
        "id": id,
        "url": "https://www.notion.so/example-catalog-row",
        "last_edited_time": "2026-12-04T07:15:40.000Z",
        "properties": {
            "名称": {"title": [{"plain_text": "Marquee"}, {"plain_text": " | Magic UI"}]},
            "类型": {"select": {"name": "组件"}},
            "状态": {"select": {"name": "待核验"}},
            "标签": {"multi_select": [{"name": "动效"}]},
            "技术栈": {"multi_select": [{"name": "React"}]},
            "个人评分": {"number": 4},
            "收藏": {"checkbox": true},
            "授权": {"rich_text": [{"plain_text": "MIT"}]},
            "原始链接": {"url": "https://magicui.design/docs/components/marquee"},
            "GitHub 资产路径": {"rich_text": [{"plain_text": path}]},
            "GitHub 提交 SHA": {"rich_text": [{"plain_text": sha}]}
        }
    })
}

#[test]
fn decodes_notion_rows_and_preserves_the_fixed_version() {
    let mut deleted = item("deleted", "assets/marquee", COMMIT_SHA);
    deleted["in_trash"] = json!(true);
    let page = json!({
        "object": "list", "has_more": true, "next_cursor": "next-notion-page",
        "results": [deleted, item("asset-row", "assets/marquee", COMMIT_SHA)]
    });
    let result = parse_query_page(page.to_string().as_bytes()).unwrap();
    assert_eq!(result.cursor.as_deref(), Some("next-notion-page"));
    assert_eq!(
        result.items,
        [CatalogItem {
            id: "asset-row".into(),
            name: "Marquee | Magic UI".into(),
            kind: "组件".into(),
            status: "待核验".into(),
            tags: vec!["动效".into()],
            technology: vec!["React".into()],
            rating: Some(4.0),
            favorite: true,
            notion_url: "https://www.notion.so/example-catalog-row".into(),
            original_url: Some("https://magicui.design/docs/components/marquee".into()),
            license: "MIT".into(),
            last_edited: "2026-12-04T07:15:40.000Z".into(),
            version: Some(AssetVersion {
                path: "assets/marquee".into(),
                commit_sha: COMMIT_SHA.into(),
            }),
        }]
    );
}

#[test]
fn rejects_nonversioned_or_unsafe_pointers_without_losing_metadata() {
    let page = json!({
        "object": "list", "has_more": false, "next_cursor": null,
        "results": [
            item("branch", "assets/marquee", "main"),
            item("traversal", "assets/../marquee", COMMIT_SHA),
            item("outside", "other/marquee", COMMIT_SHA)
        ]
    });
    let result = parse_query_page(page.to_string().as_bytes()).unwrap();
    assert_eq!(result.items.len(), 3);
    assert!(result.items.iter().all(|item| item.version.is_none()));
    assert_eq!(result.items[0].rating, Some(4.0));
}

#[test]
fn ambiguous_or_incomplete_notion_pages_never_count_as_a_complete_catalog() {
    let missing_cursor = br#"{"object":"list","has_more":true,"next_cursor":null,"results":[]}"#;
    let limited_query = br#"{"object":"list","has_more":false,"next_cursor":null,"results":[],"request_status":{"type":"incomplete","incomplete_reason":"query_result_limit_reached"}}"#;
    assert!(parse_query_page(missing_cursor).is_err());
    assert!(parse_query_page(limited_query).is_err());
}

const OTHER_SHA: &str = "fedcba0987654321fedcba0987654321fedcba09";

fn scope() -> Option<CatalogScope> {
    Some(CatalogScope {
        source_id: "01234567-89ab-cdef-0123-456789abcdef".into(),
        repository: Some("example/design-assets".into()),
    })
}

fn sample(sha: &str) -> CatalogItem {
    parse_item(&item("asset-row", "assets/marquee", sha)).unwrap()
}

async fn sync(catalog: &CatalogState, items: Vec<CatalogItem>) -> CatalogSnapshot {
    catalog
        .refresh_with(scope, |_| std::future::ready(Ok(items.clone())))
        .await
        .unwrap()
}

#[test]
fn cold_cache_restores_browsing_and_is_scoped_to_the_repository_and_source() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let catalog = CatalogState::new(Some(directory.path().into()));
        let live = sync(&catalog, vec![sample(COMMIT_SHA)]).await;
        let key = live.items[0].version_key.as_deref().unwrap();
        let grant = catalog
            .authorize_with(scope, "asset-row", Some(key))
            .unwrap();
        assert!(live.authorized);
        assert!(grant.is_valid());
        assert_eq!(grant.repository, "example/design-assets");
        assert!(catalog
            .authorize_with(scope, "asset-row", Some("wrong-key"))
            .is_none());

        let path = scope().unwrap().cache_path(directory.path());
        let persisted: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert!(persisted.get("authorized").is_none());
        assert!(persisted["items"][0].get("versionKey").is_none());

        let cold = CatalogState::new(Some(directory.path().into()));
        let cached = cold.read_with(scope).unwrap().unwrap();
        assert!(!cached.authorized);
        assert_eq!(cached.synced_at, live.synced_at);
        assert_eq!(cached.items, live.items);
        let ipc = serde_json::to_value(cached).unwrap();
        assert_eq!(ipc["items"][0]["versionKey"], key);
        assert_eq!(ipc["items"][0]["version"]["commitSha"], COMMIT_SHA);
        assert!(cold.authorize_with(scope, "asset-row", Some(key)).is_none());

        let other_repository = || {
            Some(CatalogScope {
                repository: Some("example/other-assets".into()),
                ..scope().unwrap()
            })
        };
        let other_source = || {
            Some(CatalogScope {
                source_id: "f3f4a965-b814-4113-9c96-a171d426b0fa".into(),
                ..scope().unwrap()
            })
        };
        assert_eq!(cold.read_with(other_source).unwrap(), None);
        assert_eq!(catalog.read_with(other_repository).unwrap(), None);
        assert!(!grant.is_valid());
        assert!(!catalog.read_with(scope).unwrap().unwrap().authorized);
    });
}

#[test]
fn transient_failure_keeps_the_last_snapshot_and_explicit_denial_revokes_it() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let catalog = CatalogState::new(Some(directory.path().into()));
        let original = sync(&catalog, vec![sample(COMMIT_SHA)]).await;
        let grant = catalog.authorize_with(scope, "asset-row", None).unwrap();
        let path = scope().unwrap().cache_path(directory.path());
        let saved = fs::read(&path).unwrap();
        let timed_out = catalog
            .refresh_with(scope, |_| {
                std::future::ready(Err(notion::SyncFailure {
                    reason: CatalogError::ConnectionFailed,
                    stage: notion::SyncStage::Response,
                }))
            })
            .await;
        assert_eq!(timed_out, Err(CatalogError::ConnectionFailed));
        assert_eq!(catalog.read_with(scope).unwrap(), Some(original));
        assert_eq!(fs::read(&path).unwrap(), saved);
        assert!(grant.is_valid());

        let denied = catalog
            .refresh_with(scope, |_| {
                std::future::ready(Err(notion::SyncFailure {
                    reason: CatalogError::AccessDenied,
                    stage: notion::SyncStage::Response,
                }))
            })
            .await;
        assert_eq!(denied, Err(CatalogError::AccessDenied));
        assert_eq!(catalog.read_with(scope).unwrap(), None);
        assert!(!grant.is_valid());
        assert!(catalog.authorize_with(scope, "asset-row", None).is_none());
        assert_eq!(
            CatalogState::new(Some(directory.path().into()))
                .read_with(scope)
                .unwrap(),
            None
        );
    });
}

#[test]
fn fixed_version_changes_and_complete_empty_sync_revoke_old_permissions() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let catalog = CatalogState::new(Some(directory.path().into()));
        let first = sync(&catalog, vec![sample(COMMIT_SHA)]).await;
        let key = first.items[0].version_key.as_deref().unwrap();
        let original = catalog
            .authorize_with(scope, "asset-row", Some(key))
            .unwrap();
        sync(&catalog, vec![sample(COMMIT_SHA)]).await;
        assert!(original.is_valid());

        let next = sync(&catalog, vec![sample(OTHER_SHA)]).await;
        assert!(!original.is_valid());
        assert!(catalog
            .authorize_with(scope, "asset-row", Some(key))
            .is_none());
        let new_key = next.items[0].version_key.as_deref().unwrap();
        let current = catalog
            .authorize_with(scope, "asset-row", Some(new_key))
            .unwrap();
        assert_eq!(current.version.commit_sha, OTHER_SHA);

        let empty = sync(&catalog, vec![]).await;
        assert!(empty.authorized);
        assert!(!current.is_valid());
        let cold = CatalogState::new(Some(directory.path().into()))
            .read_with(scope)
            .unwrap()
            .unwrap();
        assert!(!cold.authorized);
        assert!(cold.items.is_empty());
    });
}

#[test]
fn rejects_unscoped_or_unsafe_cache_and_keeps_live_snapshot_when_disk_write_fails() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let current = scope().unwrap();
        let path = current.cache_path(directory.path());
        let mut cache = CatalogCache {
            version: CACHE_VERSION,
            scope: current,
            synced_at: Utc::now(),
            items: vec![sample(COMMIT_SHA)],
        };
        cache.scope.repository = Some("example/other-assets".into());
        cache.write(&path).unwrap();
        let open = || {
            CatalogState::new(Some(directory.path().into()))
                .read_with(scope)
                .unwrap()
        };
        assert_eq!(open(), None);
        cache.scope = scope().unwrap();
        cache.version += 1;
        cache.write(&path).unwrap();
        assert_eq!(open(), None);
        cache.version = CACHE_VERSION;
        cache.items[0].version.as_mut().unwrap().path = "assets/../marquee".into();
        cache.write(&path).unwrap();
        assert_eq!(open(), None);

        let blocked_path = directory.path().join("not-a-directory");
        fs::write(&blocked_path, b"fixture").unwrap();
        let catalog = CatalogState::new(Some(blocked_path));
        let live = sync(&catalog, vec![sample(COMMIT_SHA)]).await;
        assert!(live.authorized);
        assert_eq!(catalog.read_with(scope).unwrap(), Some(live));
    });
}

#[test]
fn concurrent_refresh_waiters_share_one_run_while_cache_reads_continue() {
    use std::{sync::atomic::AtomicUsize, task::Poll};
    use tokio::sync::Notify;

    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let original = CatalogState::new(Some(directory.path().into()));
        sync(&original, vec![sample(COMMIT_SHA)]).await;
        let catalog = CatalogState::new(Some(directory.path().into()));
        let attempts = Arc::new(AtomicUsize::new(0));
        let release = Arc::new(Notify::new());
        let load = |_| {
            let attempts = attempts.clone();
            let release = release.clone();
            async move {
                attempts.fetch_add(1, Ordering::Relaxed);
                release.notified().await;
                Ok(vec![sample(OTHER_SHA)])
            }
        };
        let mut first = std::pin::pin!(catalog.refresh_with(scope, load));
        let mut second = std::pin::pin!(catalog.refresh_with(scope, load));
        std::future::poll_fn(|context| {
            assert!(first.as_mut().poll(context).is_pending());
            assert!(second.as_mut().poll(context).is_pending());
            Poll::Ready(())
        })
        .await;

        let cached = catalog.read_with(scope).unwrap().unwrap();
        assert!(!cached.authorized);
        assert_eq!(
            cached.items[0].item.version.as_ref().unwrap().commit_sha,
            COMMIT_SHA
        );

        release.notify_one();
        let succeeded = first.await.unwrap();
        assert_eq!(second.await.unwrap(), succeeded);
        assert!(succeeded.authorized);
        assert_eq!(attempts.load(Ordering::Relaxed), 1);
    });
}

#[test]
fn a_refresh_that_finishes_after_a_scope_change_cannot_publish_the_old_scope() {
    use std::task::Poll;
    use tokio::sync::Notify;

    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let catalog = CatalogState::new(Some(directory.path().into()));
        let initial_scope = scope().unwrap();
        let next_scope = CatalogScope {
            repository: Some("example/other-assets".into()),
            ..initial_scope.clone()
        };
        let configured = Arc::new(Mutex::new(Some(initial_scope.clone())));
        let current_scope = {
            let configured = configured.clone();
            move || configured.lock().unwrap().clone()
        };
        let release = Arc::new(Notify::new());
        let load = |scope: CatalogScope| {
            let release = release.clone();
            async move {
                if scope.repository.as_deref() == Some("example/design-assets") {
                    release.notified().await;
                    Ok(vec![sample(COMMIT_SHA)])
                } else {
                    Ok(vec![sample(OTHER_SHA)])
                }
            }
        };

        let mut pending = std::pin::pin!(catalog.refresh_with(current_scope.clone(), load));
        std::future::poll_fn(|context| {
            assert!(pending.as_mut().poll(context).is_pending());
            Poll::Ready(())
        })
        .await;
        *configured.lock().unwrap() = Some(next_scope.clone());
        assert_eq!(catalog.read_with(current_scope.clone()).unwrap(), None);

        release.notify_one();
        let latest = pending.await.unwrap();
        assert_eq!(
            latest.items[0].item.version.as_ref().unwrap().commit_sha,
            OTHER_SHA
        );
        assert!(!initial_scope.cache_path(directory.path()).exists());
        assert!(next_scope.cache_path(directory.path()).exists());
        assert_eq!(
            catalog
                .authorize_with(current_scope, "asset-row", None)
                .unwrap()
                .repository,
            "example/other-assets"
        );
    });
}
