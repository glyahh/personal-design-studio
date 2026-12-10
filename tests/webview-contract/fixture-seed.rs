impl PreviewServer {
    pub(crate) async fn open_contract_fixture(&self) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
        for _ in 0..200 {
            if self.guard_ready.load(Ordering::Acquire) {
                let port = self.port.get_or_try_init(|| self.listen()).await
                    .map_err(|error| format!("{error:?}"))?;
                let session = Uuid::new_v4().simple().to_string();
                let origin = format!("http://127.0.0.1:{port}/{session}/");
                let sentinel = std::env::var("STUDIO_CONTRACT_SENTINEL")?.parse::<u16>()?;
                let file = serde_json::to_string(&std::env::var("STUDIO_CONTRACT_FILE_URL")?)?;
                let script = format!(r#"
                    const result = {{ ran: true, opaque: globalThis.origin === 'null',
                        runtime: typeof RTCPeerConnection === 'undefined',
                        ipcBlocked: false,
                        parentBlocked: false, networkBlocked: false, fileBlocked: false,
                        styleLoaded: getComputedStyle(document.querySelector('p')).color === 'rgb(15, 65, 115)' }};
                    try {{ void parent.document.title; }} catch {{ result.parentBlocked = true; }}
                    Promise.all([
                        fetch('http://127.0.0.1:{sentinel}/sentinel', {{ mode: 'no-cors' }}).catch(() => {{ result.networkBlocked = true; }}),
                        fetch({file}).catch(() => {{ result.fileBlocked = true; }}),
                        new Promise(resolve => {{
                            const timer = setTimeout(() => {{ result.ipcBlocked = true; resolve(); }}, 700);
                            Promise.resolve().then(() => window.__TAURI_INTERNALS__.invoke('fixture_ping'))
                                .catch(() => {{ result.ipcBlocked = true; }})
                                .finally(() => {{ clearTimeout(timer); resolve(); }});
                        }}),
                    ]).then(() => parent.postMessage(result, '*'));
                "#);
                *self.active.write().unwrap() = Some(Preview {
                    grant: crate::catalog::contract_fixture_grant(),
                    session,
                    policy: preview_policy(&origin),
                    bundle: Arc::new(PreviewBundle {
                        manifest: Arc::new(PreviewManifest {
                            version: 1,
                            entry: "preview/index.html".to_owned(),
                            cover: None,
                            files: Vec::new(),
                            variants: Vec::new(),
                        }),
                        resources: HashMap::from([
                            ("preview/index.html".into(), Resource {mime: "text/html; charset=utf-8", bytes: Bytes::from_static(b"<!doctype html><link rel='stylesheet' href='probe.css'><p>Approved fixture</p><script defer src='probe.js'></script>")}),
                            ("preview/probe.css".into(), Resource {mime: "text/css; charset=utf-8", bytes: Bytes::from_static(b"p { color: rgb(15, 65, 115); }")}),
                            ("preview/probe.js".into(), Resource {mime: "text/javascript; charset=utf-8", bytes: Bytes::from(script)}),
                        ]),
                    }),
                });
                return Ok(format!("{origin}preview/index.html"));
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        Err("Preview guard did not become ready".into())
    }
}
