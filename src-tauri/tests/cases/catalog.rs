use super::*;
use serde_json::{json, Value};

const COMMIT_SHA: &str = "1234567890abcdef1234567890abcdef12345678";

fn item(id: &str, path: &str, sha: &str) -> Value {
    json!({
        "object": "page",
        "id": id,
        "url": "https://www.notion.so/example-catalog-row",
        "last_edited_time": "2026-12-04T07:15:40.000Z",
        "properties": {
            "名称": {"title": [{"plain_text": "Marquee"}, {"plain_text": " | Magic UI"}]},
            "类型": {"select": {"name": "组件"}},
            "状态": {"select": {"name": "待核验"}},
            "标签": {"multi_select": [{"name": "动效"}]},
            "技术栈": {"multi_select": [{"name": "React"}]},
            "个人评分": {"number": 4},
            "收藏": {"checkbox": true},
            "授权": {"rich_text": [{"plain_text": "MIT"}]},
            "原始链接": {"url": "https://magicui.design/docs/components/marquee"},
            "GitHub 资产路径": {"rich_text": [{"plain_text": path}]},
            "GitHub 提交 SHA": {"rich_text": [{"plain_text": sha}]}
        }
    })
}

#[test]
fn decodes_notion_rows_and_preserves_the_fixed_version() {
    let mut deleted = item("deleted", "assets/marquee", COMMIT_SHA);
    deleted["in_trash"] = json!(true);
    let page = json!({
        "object": "list", "has_more": true, "next_cursor": "next-notion-page",
        "results": [deleted, item("asset-row", "assets/marquee", COMMIT_SHA)]
    });
    let result = parse_query_page(page.to_string().as_bytes()).unwrap();
    assert_eq!(result.cursor.as_deref(), Some("next-notion-page"));
    assert_eq!(
        result.items,
        [CatalogItem {
            id: "asset-row".into(),
            name: "Marquee | Magic UI".into(),
            kind: "组件".into(),
            status: "待核验".into(),
            tags: vec!["动效".into()],
            technology: vec!["React".into()],
            rating: Some(4.0),
            favorite: true,
            notion_url: "https://www.notion.so/example-catalog-row".into(),
            original_url: Some("https://magicui.design/docs/components/marquee".into()),
            license: "MIT".into(),
            last_edited: "2026-12-04T07:15:40.000Z".into(),
            version: Some(AssetVersion {
                path: "assets/marquee".into(),
                commit_sha: COMMIT_SHA.into(),
            }),
        }]
    );
}

#[test]
fn rejects_nonversioned_or_unsafe_pointers_without_losing_metadata() {
    let page = json!({
        "object": "list", "has_more": false, "next_cursor": null,
        "results": [
            item("branch", "assets/marquee", "main"),
            item("traversal", "assets/../marquee", COMMIT_SHA),
            item("outside", "other/marquee", COMMIT_SHA)
        ]
    });
    let result = parse_query_page(page.to_string().as_bytes()).unwrap();
    assert_eq!(result.items.len(), 3);
    assert!(result.items.iter().all(|item| item.version.is_none()));
    assert_eq!(result.items[0].rating, Some(4.0));
}

#[test]
fn ambiguous_or_incomplete_notion_pages_never_count_as_a_complete_catalog() {
    let missing_cursor = br#"{"object":"list","has_more":true,"next_cursor":null,"results":[]}"#;
    let limited_query = br#"{"object":"list","has_more":false,"next_cursor":null,"results":[],"request_status":{"type":"incomplete","incomplete_reason":"query_result_limit_reached"}}"#;
    assert!(parse_query_page(missing_cursor).is_err());
    assert!(parse_query_page(limited_query).is_err());
}
