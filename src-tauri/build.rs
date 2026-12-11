fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&[
        "read_library",
        "save_record",
        "read_package",
        "preview_draft",
        "save_setting",
        "read_setting",
        "migrate_catalog",
        "sync_library",
        "resolve_conflict",
        "generate_component",
        "save_model_key",
        "cancel_generation",
        "capture_studio",
        "export_package",
        "load_reference",
        "read_catalog",
        "load_catalog",
        "open_preview",
        "prepare_preview",
        "read_asset_details",
        "read_variant_snippet",
        "close_preview",
        "load_cover",
        "load_custom_names",
        "save_custom_name",
    ]);
    let attributes = tauri_build::Attributes::new().app_manifest(manifest);
    tauri_build::try_build(attributes).expect("failed to build the Tauri application");
}
