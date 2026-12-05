fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&[
        "load_catalog",
        "open_preview",
        "close_preview",
        "load_cover",
        "load_studio_config",
        "load_custom_names",
        "save_custom_name",
    ]);
    let attributes = tauri_build::Attributes::new().app_manifest(manifest);
    tauri_build::try_build(attributes).expect("failed to build the Tauri application");
}
