use super::*;
use crate::catalog::AssetVersion;
use serde_json::json;

const REPOSITORY: &str = "example/design-assets";
const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

fn grant(repository: &str) -> AuthorizedAsset {
    AuthorizedAsset::for_test(
        repository,
        AssetVersion::checked("assets/example", COMMIT).unwrap(),
    )
}

async fn stage_preview(server: &PreviewServer) -> String {
    let port = *server
        .port
        .get_or_try_init(|| server.listen())
        .await
        .unwrap();
    let origin = format!("http://127.0.0.1:{port}");
    let pages: [(&str, &'static [u8]); 2] = [
        ("preview/index.html", b"<p>Preview contract</p>"),
        ("preview/styles/frosted.html", b"<p>Frosted</p>"),
    ];
    let manifest = serde_json::to_vec(&json!({
        "version": 1,
        "entry": "preview/index.html",
        "files": pages.map(|(path, content)| json!({
            "path": path,
            "bytes": content.len(),
            "sha256": format!("{:x}", Sha256::digest(content)),
        })),
        "variants": [{
            "id": "frosted",
            "label": "Frosted",
            "entry": "preview/styles/frosted.html",
            "snippet": {
                "path": "src/variants/frosted.html",
                "bytes": 14,
                "sha256": format!("{:x}", Sha256::digest(b"<p>Frosted</p>")),
            },
        }],
    }))
    .unwrap();
    *server.active.write().unwrap() = Some(Preview {
        grant: grant(REPOSITORY),
        session: "selected".into(),
        policy: preview_policy(&format!("{origin}/selected/")),
        bundle: Arc::new(PreviewBundle {
            manifest: Arc::new(preview_manifest::decode(&manifest).unwrap()),
            resources: pages
                .into_iter()
                .map(|(path, content)| {
                    (
                        path.into(),
                        Resource {
                            mime: "text/html; charset=utf-8",
                            bytes: Bytes::from_static(content),
                        },
                    )
                })
                .collect(),
        }),
    });
    origin
}

#[test]
fn serves_only_the_active_manifest_paths_without_browser_caching() {
    tauri::async_runtime::block_on(async {
        let server = PreviewServer::default();
        let origin = stage_preview(&server).await;
        let page = format!("{origin}/selected/preview/index.html");
        let client = Client::builder().no_proxy().build().unwrap();
        let response = client.get(&page).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "text/html; charset=utf-8"
        );
        assert!(response.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .contains("connect-src 'none'"));
        assert_eq!(
            response.bytes().await.unwrap(),
            &b"<p>Preview contract</p>"[..]
        );

        for url in [
            format!("{page}?variant=unlisted"),
            format!("{origin}/older/preview/index.html"),
            format!("{origin}/selected/preview/another.html"),
            format!("{origin}/selected/src/variants/frosted.html"),
        ] {
            assert!(!server.permits_url(&Url::parse(&url).unwrap()));
            let response = client.get(url).send().await.unwrap();
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
            assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        }

        server.close("older");
        assert_eq!(
            client.get(&page).send().await.unwrap().status(),
            StatusCode::OK
        );
        server.close("selected");
        let response = client.get(&page).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    });
}

#[test]
fn hover_open_requires_a_ready_bundle_for_the_authorized_version() {
    tauri::async_runtime::block_on(async {
        let server = PreviewServer::default();
        let origin = stage_preview(&server).await;
        server.mark_guard_ready();
        let selected = server.active.write().unwrap().take().unwrap();
        let old_url = Url::parse(&format!("{origin}/selected/preview/index.html")).unwrap();
        let (sender, bundle) = watch::channel(None);
        let other = grant("another/design-assets");
        let (other_sender, other_bundle) = watch::channel(None);
        *server.warmed.write().unwrap() = vec![
            WarmedPreview {
                grant: selected.grant.clone(),
                bundle,
            },
            WarmedPreview {
                grant: other.clone(),
                bundle: other_bundle,
            },
        ];

        assert!(matches!(
            server.open(grant(REPOSITORY), None, true).await,
            Err(PreviewError::BundleUnavailable)
        ));
        assert!(matches!(
            server.prepare(grant("third/design-assets")).await,
            Ok(PrepareStatus::Busy)
        ));
        sender.send_replace(Some(selected.bundle.clone()));
        drop(sender);

        assert!(!server.permits_url(&old_url));
        assert!(server.active.read().unwrap().is_none());
        assert!(matches!(
            server.open(other.clone(), None, true).await,
            Err(PreviewError::BundleUnavailable)
        ));
        let other_preparation = server.prepare(other.clone());
        tokio::pin!(other_preparation);
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(other_preparation.as_mut().poll(&mut context).is_pending());
        other_sender.send_replace(Some(selected.bundle));
        drop(other_sender);
        assert!(matches!(other_preparation.await, Ok(PrepareStatus::Ready)));

        let ticket = server.open(grant(REPOSITORY), None, true).await.unwrap();
        let url = Url::parse(&ticket.url).unwrap();
        assert!(server.permits_url(&url));
        let other_ticket = server.open(other, None, true).await.unwrap();
        assert!(!server.permits_url(&url));
        assert!(server.permits_url(&Url::parse(&other_ticket.url).unwrap()));
        server.close(&other_ticket.session);

        let next = server.open(grant(REPOSITORY), None, true).await.unwrap();
        assert_ne!(ticket.session, next.session);
        selected.grant.revoke_for_test();
        server.close(&next.session);
        assert!(matches!(
            server.open(grant(REPOSITORY), None, true).await,
            Err(PreviewError::BundleUnavailable)
        ));
    });
}

#[test]
fn reuses_the_verified_bundle_and_revokes_tickets_on_switch_or_access_loss() {
    tauri::async_runtime::block_on(async {
        let server = PreviewServer::default();
        let origin = stage_preview(&server).await;
        server.mark_guard_ready();

        assert_eq!(
            server.describe(grant(REPOSITORY)).await.unwrap(),
            vec![VariantSummary {
                id: "frosted".into(),
                label: "Frosted".into(),
                description: String::new(),
            }]
        );
        assert!(server
            .cached_manifest(&grant("another/design-assets"))
            .unwrap()
            .is_none());
        assert!(matches!(
            server.open(grant(REPOSITORY), Some("missing"), false).await,
            Err(PreviewError::InvalidAsset)
        ));
        assert!(server
            .permits_url(&Url::parse(&format!("{origin}/selected/preview/index.html")).unwrap()));

        let ticket = server
            .open(grant(REPOSITORY), Some("frosted"), false)
            .await
            .unwrap();
        assert_ne!(ticket.session, "selected");
        assert!(ticket.url.ends_with("/preview/styles/frosted.html"));
        assert!(!server
            .permits_url(&Url::parse(&format!("{origin}/selected/preview/index.html")).unwrap()));
        server.close("selected");

        let url = Url::parse(&ticket.url).unwrap();
        let client = Client::builder().no_proxy().build().unwrap();
        assert!(server.permits_url(&url));
        let page = client.get(url.clone()).send().await.unwrap();
        assert!(page.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .contains(&format!("{origin}/{}/", ticket.session)));
        assert_eq!(page.bytes().await.unwrap(), &b"<p>Frosted</p>"[..]);

        server
            .active
            .read()
            .unwrap()
            .as_ref()
            .unwrap()
            .grant
            .revoke_for_test();
        assert!(!server.permits_url(&url));
        assert_eq!(
            client.get(url).send().await.unwrap().status(),
            StatusCode::NOT_FOUND
        );
    });
}

#[test]
fn coalesces_manifest_reads_and_retries_failures() {
    tauri::async_runtime::block_on(async {
        let server = PreviewServer::default();
        let first = grant(REPOSITORY);
        let second = grant(REPOSITORY);
        assert!(matches!(
            server
                .load_manifest(&first, || async { Err(PreviewError::ConnectionFailed) })
                .await,
            Err(PreviewError::ConnectionFailed)
        ));

        let reads = std::cell::Cell::new(0);
        let load = || async {
            reads.set(reads.get() + 1);
            tokio::task::yield_now().await;
            let body = json!({
                "version": 1,
                "entry": "preview/index.html",
                "files": [{
                    "path": "preview/index.html",
                    "bytes": 1,
                    "sha256": "0".repeat(64),
                }],
            });
            Ok(preview_manifest::decode(body.to_string().as_bytes()).unwrap())
        };
        let (left, right) = futures_util::future::join(
            server.load_manifest(&first, load),
            server.load_manifest(&second, load),
        )
        .await;
        assert!(Arc::ptr_eq(&left.unwrap(), &right.unwrap()));
        assert_eq!(reads.get(), 1);

        let next = AuthorizedAsset::for_test(
            REPOSITORY,
            AssetVersion::checked("assets/example", &"a".repeat(40)).unwrap(),
        );
        server.load_manifest(&next, load).await.unwrap();
        assert_eq!(reads.get(), 2);

        first.revoke_for_test();
        assert!(matches!(
            server.load_manifest(&first, load).await,
            Err(PreviewError::AccessDenied)
        ));
        assert_eq!(reads.get(), 2);
    });
}

#[test]
fn checks_the_declared_byte_count_and_hash() {
    let bytes = b"<p>Frosted</p>";
    let mut file = PreviewFile {
        path: "src/variants/frosted.html".into(),
        bytes: bytes.len(),
        sha256: format!("{:X}", Sha256::digest(bytes)),
    };
    assert!(check_integrity(&file, bytes).is_ok());
    assert!(matches!(
        check_integrity(&file, b"<p>Altered</p>"),
        Err(PreviewError::InvalidAsset)
    ));
    file.bytes += 1;
    assert!(matches!(
        check_integrity(&file, bytes),
        Err(PreviewError::InvalidAsset)
    ));
}
