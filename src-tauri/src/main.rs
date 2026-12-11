#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::{Arc, RwLock},
};

use tauri::{Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

mod asset_preview;
mod authoring;
mod catalog;
mod config;
mod library;
mod notion;
mod preview_manifest;
mod sync;
mod windows_preview;

#[derive(Default)]
struct Studio {
    catalog: catalog::CatalogState,
    previews: Arc<asset_preview::PreviewServer>,
    names_file: RwLock<Option<PathBuf>>,
    custom_names: RwLock<HashMap<String, String>>,
}

fn is_gallery(window: &WebviewWindow) -> bool {
    window.label() == "main" && window.url().is_ok_and(|url| windows_preview::app_url(&url))
}

#[tauri::command]
async fn read_catalog(
    window: WebviewWindow,
    studio: State<'_, Studio>,
) -> Result<Option<catalog::CatalogSnapshot>, notion::CatalogError> {
    if !is_gallery(&window) {
        return Err(notion::CatalogError::UntrustedWindow);
    }
    studio.catalog.read()
}

#[tauri::command]
async fn load_catalog(
    window: WebviewWindow,
    studio: State<'_, Studio>,
) -> Result<catalog::CatalogSnapshot, notion::CatalogError> {
    if !is_gallery(&window) {
        return Err(notion::CatalogError::UntrustedWindow);
    }
    studio.catalog.refresh().await
}

#[tauri::command]
async fn open_preview(
    window: WebviewWindow,
    studio: State<'_, Studio>,
    id: String,
    version_key: String,
    variant_id: Option<String>,
    warmed_only: Option<bool>,
) -> Result<asset_preview::PreviewTicket, asset_preview::PreviewError> {
    let grant = preview_grant(&window, &studio, &id, &version_key)?;
    studio
        .previews
        .open(grant, variant_id.as_deref(), warmed_only.unwrap_or(false))
        .await
}

#[tauri::command]
async fn prepare_preview(
    window: WebviewWindow,
    studio: State<'_, Studio>,
    id: String,
    version_key: String,
) -> Result<asset_preview::PrepareStatus, asset_preview::PreviewError> {
    let grant = preview_grant(&window, &studio, &id, &version_key)?;
    studio.previews.prepare(grant).await
}

fn preview_grant(
    window: &WebviewWindow,
    studio: &Studio,
    id: &str,
    version_key: &str,
) -> Result<catalog::AuthorizedAsset, asset_preview::PreviewError> {
    if !is_gallery(window) {
        return Err(asset_preview::PreviewError::AccessDenied);
    }
    if let Some(grant) = window.state::<library::Library>().grant(id, version_key) {
        return Ok(grant);
    }
    studio
        .catalog
        .authorize(id, Some(version_key))
        .ok_or(asset_preview::PreviewError::MissingVersion)
}

#[tauri::command]
async fn read_asset_details(
    window: WebviewWindow,
    studio: State<'_, Studio>,
    id: String,
    version_key: String,
) -> Result<Vec<asset_preview::VariantSummary>, asset_preview::PreviewError> {
    let grant = preview_grant(&window, &studio, &id, &version_key)?;
    studio.previews.describe(grant).await
}

#[tauri::command]
async fn read_variant_snippet(
    window: WebviewWindow,
    studio: State<'_, Studio>,
    id: String,
    version_key: String,
    variant_id: String,
) -> Result<String, asset_preview::PreviewError> {
    let grant = preview_grant(&window, &studio, &id, &version_key)?;
    studio
        .previews
        .read_variant_snippet(grant, &variant_id)
        .await
}

#[tauri::command]
fn close_preview(window: WebviewWindow, studio: State<'_, Studio>, session: String) {
    if is_gallery(&window) {
        studio.previews.close(&session);
    }
}

#[tauri::command]
async fn load_cover(
    window: WebviewWindow,
    studio: State<'_, Studio>,
    id: String,
    version_key: String,
) -> Result<String, asset_preview::PreviewError> {
    let grant = preview_grant(&window, &studio, &id, &version_key)?;
    studio.previews.load_cover(grant).await
}

#[tauri::command]
fn load_custom_names(
    window: WebviewWindow,
    studio: State<'_, Studio>,
) -> Result<HashMap<String, String>, String> {
    if !is_gallery(&window) {
        return Err("untrustedWindow".into());
    }
    studio
        .custom_names
        .read()
        .map(|names| names.clone())
        .map_err(|_| "unavailable".into())
}

#[tauri::command]
fn save_custom_name(
    window: WebviewWindow,
    studio: State<'_, Studio>,
    id: String,
    name: String,
) -> Result<HashMap<String, String>, String> {
    if !is_gallery(&window) {
        return Err("untrustedWindow".into());
    }
    if id.trim().is_empty() || id.len() > 128 {
        return Err("invalidId".into());
    }
    let cleaned = name.trim();
    if cleaned.chars().count() > 120 {
        return Err("nameTooLong".into());
    }
    let snapshot = {
        let mut names = studio
            .custom_names
            .write()
            .map_err(|_| "unavailable".to_string())?;
        if cleaned.is_empty() {
            names.remove(&id);
        } else {
            names.insert(id, cleaned.to_owned());
        }
        names.clone()
    };
    if let Ok(path_guard) = studio.names_file.read() {
        if let Some(path) = path_guard.as_ref() {
            let serialized = serde_json::to_string_pretty(&snapshot)
                .map_err(|_| "serializeFailed".to_string())?;
            fs::write(path, serialized).map_err(|_| "writeFailed".to_string())?;
        }
    }
    Ok(snapshot)
}

#[cfg(target_os = "windows")]
fn apply_windows_transparent_border(window: &WebviewWindow) {
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWCP_ROUND: u32 = 2;
    const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;

    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: *mut std::ffi::c_void,
            dw_attribute: u32,
            pv_attribute: *const std::ffi::c_void,
            cb_attribute: u32,
        ) -> i32;
    }

    if let Ok(hwnd) = window.hwnd() {
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd.0,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&DWMWCP_ROUND as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd.0,
                DWMWA_BORDER_COLOR,
                (&DWMWA_COLOR_NONE as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
        }
    }
}

fn main() -> tauri::Result<()> {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            library::read_library,
            library::save_record,
            library::read_package,
            library::preview_draft,
            library::save_setting,
            library::read_setting,
            library::migrate_catalog,
            sync::sync_library,
            sync::resolve_conflict,
            sync::read_sync,
            sync::cancel_sync_connection,
            sync::connect_sync,
            sync::confirm_sync,
            sync::set_sync_enabled,
            sync::sync_online,
            authoring::generate_component,
            authoring::save_model_key,
            authoring::cancel_generation,
            library::capture_studio,
            library::export_package,
            authoring::load_reference,
            read_catalog,
            load_catalog,
            open_preview,
            prepare_preview,
            read_asset_details,
            read_variant_snippet,
            close_preview,
            load_cover,
            load_custom_names,
            save_custom_name
        ])
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .setup(|app| {
            let data_dir = app.path().app_local_data_dir()?;
            app.manage(library::Library::open(data_dir).map_err(std::io::Error::other)?);
            app.manage(authoring::Jobs::default());
            app.manage(Studio {
                catalog: catalog::CatalogState::new(app.path().app_local_data_dir().ok()),
                ..Studio::default()
            });
            let executable = std::env::current_exe()?;
            let install_directory = executable.parent().ok_or("missing application directory")?;
            let webview_data = install_directory.join("WebView2");
            let names_path = install_directory.join("studio-names.json");
            {
                let studio = app.state::<Studio>();
                if let Ok(mut target) = studio.names_file.write() {
                    *target = Some(names_path.clone());
                }
                if let Ok(raw) = fs::read_to_string(&names_path) {
                    if let Ok(parsed) = serde_json::from_str::<HashMap<String, String>>(&raw) {
                        if let Ok(mut names) = studio.custom_names.write() {
                            *names = parsed;
                        }
                    }
                }
            }

            let window =
                WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                    .title("Personal Design Studio")
                    .inner_size(1380.0, 860.0)
                    .min_inner_size(920.0, 580.0)
                    .decorations(false)
                    .shadow(true)
                    .center()
                    .data_directory(webview_data)
                    .incognito(true)
                    .devtools(false)
                    .on_navigation(windows_preview::app_url)
                    .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
                    .build()?;
            #[cfg(target_os = "windows")]
            apply_windows_transparent_border(&window);
            sync::start(window.clone());
            let previews = Arc::clone(&app.state::<Studio>().previews);
            window.with_webview(move |webview| {
                let _ = windows_preview::install(webview, previews);
            })?;
            Ok(())
        })
        .run(tauri::generate_context!())
}
