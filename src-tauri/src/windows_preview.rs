use std::{error::Error, sync::Arc};

use tauri::{webview::PlatformWebview, Url};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Settings3, ICoreWebView2Settings5, ICoreWebView2_22, ICoreWebView2_4,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
};
use webview2_com::{
    take_pwstr, AddScriptToExecuteOnDocumentCreatedCompletedHandler, DownloadStartingEventHandler,
    NavigationStartingEventHandler, WebResourceRequestedEventHandler,
};
use windows_core::{Interface, HSTRING, PWSTR};

use crate::asset_preview::PreviewServer;

const NO_DIRECT_NETWORK: &str = r#"
for (const name of ['RTCPeerConnection', 'webkitRTCPeerConnection', 'RTCIceGatherer',
  'RTCIceTransport', 'RTCDtlsTransport', 'RTCQuicTransport', 'WebTransport']) {
  Object.defineProperty(globalThis, name, { value: undefined, configurable: false, writable: false });
}
"#;

pub fn app_url(url: &Url) -> bool {
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    (matches!(url.scheme(), "http" | "https")
        && url.host_str() == Some("tauri.localhost")
        && url.port().is_none())
        || (cfg!(debug_assertions)
            && url.scheme() == "http"
            && url.host_str() == Some("127.0.0.1")
            && url.port() == Some(1420))
}

pub fn install(
    handle: PlatformWebview,
    previews: Arc<PreviewServer>,
) -> Result<(), Box<dyn Error>> {
    // Tauri runs with_webview on the owning WebView UI thread.
    let webview = unsafe { handle.controller().CoreWebView2()? };
    let environment = handle.environment();
    let navigation = Arc::clone(&previews);
    let readiness = Arc::clone(&previews);

    unsafe {
        let settings = webview.Settings()?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        settings.SetIsZoomControlEnabled(false)?;
        settings.SetIsBuiltInErrorPageEnabled(false)?;
        if let Ok(settings3) = settings.cast::<ICoreWebView2Settings3>() {
            let _ = settings3.SetAreBrowserAcceleratorKeysEnabled(false);
        }
        if let Ok(settings5) = settings.cast::<ICoreWebView2Settings5>() {
            let _ = settings5.SetIsPinchZoomEnabled(false);
        }
        webview.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    let allowed =
                        Url::parse(&take_pwstr(uri)).is_ok_and(|url| navigation.permits_url(&url));
                    if !allowed {
                        args.SetCancel(true)?;
                    }
                }
                Ok(())
            })),
            &mut 0,
        )?;
        webview.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetHandled(true)?;
                    args.SetCancel(true)?;
                }
                Ok(())
            })),
            &mut 0,
        )?;

        webview
            .cast::<ICoreWebView2_22>()?
            .AddWebResourceRequestedFilterWithRequestSourceKinds(
                &HSTRING::from("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?;
        webview.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut uri = PWSTR::null();
                    args.Request()?.Uri(&mut uri)?;
                    let allowed = Url::parse(&take_pwstr(uri)).is_ok_and(|url| {
                        app_url(&url)
                            || previews.permits_url(&url)
                            || (matches!(url.scheme(), "http" | "https")
                                && url.host_str() == Some("ipc.localhost")
                                && url.port().is_none())
                            || (url.scheme() == "data" && url.path().starts_with("image/"))
                    });
                    if !allowed {
                        let response = environment.CreateWebResourceResponse(
                            None,
                            403,
                            &HSTRING::from("Forbidden"),
                            &HSTRING::from("Cache-Control: no-store\r\n"),
                        )?;
                        args.SetResponse(&response)?;
                    }
                }
                Ok(())
            })),
            &mut 0,
        )?;

        webview.AddScriptToExecuteOnDocumentCreated(
            &HSTRING::from(NO_DIRECT_NETWORK),
            &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
                move |result, _| {
                    result?;
                    readiness.mark_guard_ready();
                    Ok(())
                },
            )),
        )?;
    }
    Ok(())
}
