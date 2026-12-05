use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetVersion {
    pub path: String,
    pub commit_sha: String,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogItem {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub status: String,
    pub tags: Vec<String>,
    pub technology: Vec<String>,
    pub rating: Option<f64>,
    pub favorite: bool,
    pub notion_url: String,
    pub original_url: Option<String>,
    pub license: String,
    pub last_edited: String,
    pub version: Option<AssetVersion>,
}

#[derive(Debug, PartialEq)]
pub struct CatalogPage {
    pub items: Vec<CatalogItem>,
    pub cursor: Option<String>,
}

#[derive(Deserialize)]
struct NotionPage {
    object: String,
    results: Vec<Value>,
    has_more: bool,
    next_cursor: Option<String>,
    request_status: Option<Value>,
}

pub fn parse_query_page(body: &[u8]) -> Result<CatalogPage, serde_json::Error> {
    let page: NotionPage = serde_json::from_slice(body)?;
    if page.object != "list"
        || page
            .request_status
            .is_some_and(|status| status["type"] != "complete")
    {
        return Err(serde::de::Error::custom(
            "Notion query returned an incomplete result",
        ));
    }
    let cursor = if page.has_more {
        let cursor = page
            .next_cursor
            .filter(|value| !value.is_empty())
            .ok_or_else(|| serde::de::Error::custom("Notion omitted the pagination cursor"))?;
        Some(cursor)
    } else {
        None
    };
    let items = page.results.iter().filter_map(parse_item).collect();
    Ok(CatalogPage { items, cursor })
}

fn parse_item(row: &Value) -> Option<CatalogItem> {
    if row["object"] != "page"
        || ["archived", "is_archived", "in_trash"]
            .iter()
            .any(|key| row[key] == true)
    {
        return None;
    }

    let properties = row.get("properties")?.as_object()?;
    let property = |name| properties.get(name).unwrap_or(&Value::Null);
    let id = row["id"].as_str()?.to_owned();
    let name = rich_text(property("名称"), "title");
    if name.trim().is_empty() || id.is_empty() {
        return None;
    }
    let path = rich_text(property("GitHub 资产路径"), "rich_text");
    let commit_sha = rich_text(property("GitHub 提交 SHA"), "rich_text");
    Some(CatalogItem {
        id,
        name,
        kind: property("类型")["select"]["name"]
            .as_str()
            .unwrap_or("未分类")
            .into(),
        status: property("状态")["select"]["name"]
            .as_str()
            .unwrap_or("待整理")
            .into(),
        tags: options(property("标签")),
        technology: options(property("技术栈")),
        rating: property("个人评分")["number"].as_f64(),
        favorite: property("收藏")["checkbox"].as_bool().unwrap_or(false),
        notion_url: row["url"].as_str()?.into(),
        original_url: property("原始链接")["url"].as_str().map(str::to_owned),
        license: rich_text(property("授权"), "rich_text"),
        last_edited: row["last_edited_time"].as_str()?.into(),
        version: AssetVersion::checked(&path, &commit_sha),
    })
}

fn rich_text(property: &Value, key: &str) -> String {
    property[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|span| span["plain_text"].as_str())
        .collect()
}

fn options(property: &Value) -> Vec<String> {
    property["multi_select"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|option| option["name"].as_str().map(str::to_owned))
        .collect()
}

impl AssetVersion {
    pub fn checked(path: &str, commit_sha: &str) -> Option<Self> {
        let slug = path.strip_prefix("assets/")?;
        if !(1..=80).contains(&slug.len())
            || !slug
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        {
            return None;
        }
        if commit_sha.len() != 40 || !commit_sha.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        Some(Self {
            path: path.into(),
            commit_sha: commit_sha.to_ascii_lowercase(),
        })
    }
}

#[cfg(test)]
#[path = "../tests/cases/catalog.rs"]
mod tests;
