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
    assert!(output.variants.is_empty());
}

fn variant(id: &str, entry: &str) -> Value {
    json!({
        "id": id,
        "label": "材质",
        "entry": entry,
        "snippet": file(&format!("src/variants/{id}.html"), 32),
    })
}

fn collection(variants: Vec<Value>) -> Value {
    json!({
        "version": 1,
        "entry": "preview/index.html",
        "files": [
            file("preview/index.html", 10),
            file("preview/styles/frosted.html", 48),
            file("preview/styles/clear.html", 56),
        ],
        "variants": variants,
    })
}

#[test]
fn accepts_ordered_variants_with_separate_snippets() {
    let mut clear = variant("clear", "preview/styles/clear.html");
    clear["description"] = json!("透明玻璃");
    let input = collection(vec![
        variant("frosted", "preview/styles/frosted.html"),
        clear,
    ]);
    let output = decode(&serde_json::to_vec(&input).unwrap()).unwrap();
    assert_eq!(output.entry, "preview/index.html");
    assert_eq!(output.variants[0].summary.id, "frosted");
    assert_eq!(output.variants[0].summary.description, "");
    let clear = output.variant("clear").unwrap();
    assert_eq!(clear.entry, "preview/styles/clear.html");
    assert_eq!(clear.summary.description, "透明玻璃");
    assert_eq!(clear.snippet.path, "src/variants/clear.html");
    assert!(output.variant("missing").is_none());
}

#[test]
fn rejects_ambiguous_variants_and_incorrect_snippet_metadata() {
    let frosted = variant("frosted", "preview/styles/frosted.html");
    let mut wrong_snippet_path = frosted.clone();
    wrong_snippet_path["snippet"]["path"] = json!("preview/styles/frosted.html");
    let mut wrong_snippet_hash = frosted.clone();
    wrong_snippet_hash["snippet"]["sha256"] = json!("123");
    let mut oversize_snippet = frosted.clone();
    oversize_snippet["snippet"]["bytes"] = json!(MAX_VARIANT_SNIPPET_BYTES + 1);
    for variants in [
        vec![
            frosted.clone(),
            variant("frosted", "preview/styles/clear.html"),
        ],
        vec![frosted, variant("clear", "preview/styles/frosted.html")],
        vec![variant("frosted", "preview/styles/unlisted.html")],
        vec![variant("Frosted", "preview/styles/frosted.html")],
        vec![wrong_snippet_path],
        vec![wrong_snippet_hash],
        vec![oversize_snippet],
    ] {
        let input = collection(variants);
        assert!(
            decode(&serde_json::to_vec(&input).unwrap()).is_err(),
            "Must reject {input}"
        );
    }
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
