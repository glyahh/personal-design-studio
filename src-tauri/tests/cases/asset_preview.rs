use super::*;

#[test]
fn serves_only_the_active_manifest_paths_without_browser_caching() {
    tauri::async_runtime::block_on(async {
        let server = PreviewServer::default();
        let port = *server
            .port
            .get_or_try_init(|| server.listen())
            .await
            .unwrap();
        let origin = format!("http://127.0.0.1:{port}");
        let page = format!("{origin}/selected/preview/index.html");
        *server.active.write().unwrap() = Some(Preview {
            session: "selected".into(),
            policy: preview_policy(&format!("{origin}/selected/")),
            resources: HashMap::from([(
                "preview/index.html".into(),
                Resource {
                    mime: "text/html; charset=utf-8",
                    bytes: Bytes::from_static(b"<p>Preview contract</p>"),
                },
            )]),
        });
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
        ] {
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
