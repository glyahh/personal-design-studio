use super::*;
use serde_json::{json, Value};

const HASH: &str = "1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef";

fn manifest(entry: &str, files: Vec<Value>) -> String {
    json!({"version": 1, "entry": entry, "files": files}).to_string()
}

fn file(path: &str, bytes: usize) -> Value {
    json!({"path": path, "bytes": bytes, "sha256": HASH})
}

#[test]
fn accepts_an_entry_and_assets_inside_one_version() {
    let input = manifest(
        "preview/index.html",
        vec![
            file("preview/index.html", 10),
            file("preview/assets/main.js", 99),
        ],
    );
    let output = decode(input.as_bytes()).unwrap();
    assert_eq!(output.entry, "preview/index.html");
    assert_eq!(output.files[1].path, "preview/assets/main.js");
    assert_eq!(output.files[1].sha256, HASH);
}

#[test]
fn refuses_traversal_missing_entrances_duplicate_paths_and_oversize_assets() {
    let entry = "preview/index.html";
    let entry_file = file(entry, 10);
    let bad_manifests = [
        manifest(
            entry,
            vec![entry_file.clone(), file("preview/%2e%2e/source.ts", 1)],
        ),
        manifest(
            entry,
            vec![entry_file.clone(), file("preview/../source.ts", 1)],
        ),
        manifest(entry, vec![file("preview/main.js", 1)]),
        manifest(entry, vec![entry_file.clone(), entry_file.clone()]),
        manifest(
            entry,
            vec![entry_file, file("preview/main.js", MAX_PREVIEW_BYTES)],
        ),
    ];
    for body in bad_manifests {
        assert!(decode(body.as_bytes()).is_err(), "Must reject {body}");
    }
}
