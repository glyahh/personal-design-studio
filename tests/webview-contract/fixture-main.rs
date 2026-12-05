#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering}};

use tauri::{WebviewUrl, WebviewWindowBuilder};

mod asset_preview;
mod catalog;
mod config;
mod notion;
mod preview_manifest;
mod windows_preview;

static FIXTURE_CALLS: AtomicUsize = AtomicUsize::new(0);

#[tauri::command]
fn fixture_ping() -> usize {
    FIXTURE_CALLS.fetch_add(1, Ordering::Relaxed) + 1
}

fn main() -> tauri::Result<()> {
    tauri::Builder::default().invoke_handler(tauri::generate_handler![fixture_ping]).setup(|app| {
        let previews = Arc::new(asset_preview::PreviewServer::default());
        let load_previews = Arc::clone(&previews);
        let started = Arc::new(AtomicBool::new(false));
        let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
            .title("Studio preview contract fixture")
            .visible(false)
            .data_directory(std::env::current_dir()?.join("isolated-webview"))
            .incognito(true)
            .on_navigation(windows_preview::app_url)
            .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
            .on_page_load(move |window, payload| {
                if !matches!(payload.event(), tauri::webview::PageLoadEvent::Finished)
                    || started.swap(true, Ordering::Relaxed)
                {
                    return;
                }
                let window = window.clone();
                let previews = Arc::clone(&load_previews);
                tauri::async_runtime::spawn(async move {
                    let result = previews.open_contract_fixture().await;
                    let script = match result {
                        Ok(url) => format!("window.showFixture({});", serde_json::to_string(&url).unwrap()),
                        Err(error) => format!("window.fixtureError({});", serde_json::to_string(&error.to_string()).unwrap()),
                    };
                    window.eval(script).unwrap();
                });
            })
            .build()?;
        window.with_webview(move |handle| {
            if let Err(error) = windows_preview::install(handle, previews) {
                eprintln!("Guard setup failed: {error}");
            }
        })?;
        Ok(())
    }).run(tauri::generate_context!())
}
