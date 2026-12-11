use super::*;
use crate::sync::{drive, wire::hash};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::io::{Cursor, Read};

const VERSIONS: &str = "素材版本 · Personal Design Studio";
const CARDS: &str = "素材库 · Personal Design Studio";
const CHANGED: &str = "Notion 素材库结构已改变，请核对所选页面";
const DAMAGED: &str = "Notion 附件与记录不一致，已保留原文件";
const EDITED: &str = "Notion 目录卡片已被修改，请核对后重试";

pub(super) fn text(value: &Value) -> String {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|run| {
            run["plain_text"]
                .as_str()
                .or_else(|| run["text"]["content"].as_str())
        })
        .collect()
}

fn rich(value: &str) -> Value {
    if value.is_empty() {
        return json!([]);
    }
    json!([{"type":"text","text":{"content":value}}])
}

fn prop(row: &Value, name: &str) -> String {
    text(&row["properties"][name]["rich_text"])
}

fn file_ref(id: &str) -> Value {
    json!({"type":"file_upload","file_upload":{"id":id}})
}

fn schema(name: &str) -> Value {
    if name == VERSIONS {
        json!({"名称":{"title":{}},"存储键":{"rich_text":{}},"附件":{"files":{}},
            "素材 ID":{"rich_text":{}},"素材包":{"url":{}},"封面编号":{"rich_text":{}}})
    } else {
        json!({"名称":{"title":{}},"素材 ID":{"rich_text":{}},"版本":{"rich_text":{}},
            "标签":{"rich_text":{}},"分类":{"rich_text":{}},"素材包":{"url":{}},
            "收藏":{"checkbox":{}},"废纸篓":{"checkbox":{}},"目录校验":{"rich_text":{}}})
    }
}

fn package_cover(bytes: &[u8]) -> Option<(&'static str, Vec<u8>)> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let manifest: Value =
        serde_json::from_reader(archive.by_name("manifest.json").ok()?.take(256 * 1024)).ok()?;
    let name = manifest["cover"].as_str().unwrap_or("cover.webp");
    let mime = match name.rsplit('.').next()?.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => return None,
    };
    let mut data = vec![];
    archive
        .by_name(name)
        .ok()?
        .take((2 * MIB + 1) as u64)
        .read_to_end(&mut data)
        .ok()?;
    (!data.is_empty() && data.len() <= 2 * MIB).then_some((mime, data))
}

fn fingerprint(p: &Value) -> Result<String> {
    let fields = json!([
        text(&p["名称"]["title"]),
        text(&p["素材 ID"]["rich_text"]),
        text(&p["版本"]["rich_text"]),
        text(&p["标签"]["rich_text"]),
        text(&p["分类"]["rich_text"]),
        p["素材包"]["url"],
        p["收藏"]["checkbox"],
        p["废纸篓"]["checkbox"]
    ]);
    Ok(hash(&serde_json::to_vec(&fields).map_err(|_| BAD)?))
}

impl Api {
    async fn source(&self, name: &str, create: bool) -> Result<Option<String>> {
        let path = format!("blocks/{}/children", self.page);
        let blocks = self.pages(&path, None).await?;
        let mut matching = blocks
            .iter()
            .filter(|b| b["type"] == "child_database" && b["child_database"]["title"] == name);
        let signature = format!("Personal Design Studio v2 · {} · {name}", self.page);
        let db = if let Some(block) = matching.next() {
            if matching.next().is_some() {
                return Err(CHANGED.into());
            }
            let id = uuid(&block["id"])?;
            self.read(&format!("databases/{id}")).await?
        } else if create {
            self.post(
                "databases",
                json!({"parent":{"type":"page_id","page_id":self.page},
                "title":rich(name),"description":rich(&signature),"is_inline":name==CARDS,
                "initial_data_source":{"properties":schema(name)}}),
            )
            .await?
        } else {
            return Ok(None);
        };
        let sources = db["data_sources"].as_array().ok_or(CHANGED)?;
        if db["in_trash"] != false
            || uuid(&db["parent"]["page_id"])? != self.page
            || text(&db["description"]) != signature
            || sources.len() != 1
        {
            return Err(CHANGED.into());
        }
        Ok(Some(uuid(&sources[0]["id"])?))
    }

    async fn rows(&self, source: &str, field: &str, condition: Value) -> Result<Vec<Value>> {
        self.pages(
            &format!("data_sources/{source}/query"),
            Some(json!({"property":field,"rich_text":condition})),
        )
        .await
    }

    async fn find(&self, source: &str, key: &str) -> Result<Option<Value>> {
        let rows = self.rows(source, "存储键", json!({"equals":key})).await?;
        if rows.iter().any(|row| prop(row, "存储键") != key) {
            return Err(CHANGED.into());
        }
        if key == "library.json" && rows.len() > 1 {
            return Err(CHANGED.into());
        }
        Ok(rows.into_iter().next())
    }

    pub(super) async fn list(&self) -> Result<Vec<String>> {
        let Some(source) = self.source(VERSIONS, false).await? else {
            return Ok(vec![]);
        };
        let rows = self
            .rows(&source, "存储键", json!({"starts_with":"revisions/"}))
            .await?;
        let mut keys = HashSet::new();
        for row in rows {
            let key = prop(&row, "存储键");
            drive::check_key(&key)?;
            let id = key
                .strip_prefix("revisions/")
                .and_then(|s| s.strip_suffix(".json"))
                .ok_or(BAD)?;
            keys.insert(id.to_owned());
        }
        Ok(keys.into_iter().collect())
    }

    pub(super) async fn get(&self, key: &str) -> Result<Vec<u8>> {
        drive::check_key(key)?;
        let source = self.source(VERSIONS, false).await?.ok_or("missing")?;
        let row = self.find(&source, key).await?.ok_or("missing")?;
        self.download(row, key).await
    }

    async fn download(&self, mut row: Value, key: &str) -> Result<Vec<u8>> {
        let limit = if key.ends_with(".zip") {
            192 * MIB
        } else {
            5 * MIB
        };
        for attempt in 0..2 {
            let files = row["properties"]["附件"]["files"]
                .as_array()
                .ok_or(DAMAGED)?;
            if files.len() != 1 || prop(&row, "存储键") != key {
                return Err(DAMAGED.into());
            }
            let url = self.download_url(&files[0])?;
            // The signed storage request must never carry the integration token.
            let res = self.client.get(url).send().await.map_err(|_| NETWORK)?;
            if matches!(res.status().as_u16(), 401 | 403) && attempt == 0 {
                row = self.read(&format!("pages/{}", uuid(&row["id"])?)).await?;
                continue;
            }
            let bytes = drive::bytes(res, limit, DAMAGED).await?;
            if key != "library.json" && !key.contains(&hash(&bytes)) {
                return Err(DAMAGED.into());
            }
            return Ok(bytes);
        }
        Err(DAMAGED.into())
    }

    pub(super) async fn put(&self, key: &str, bytes: &[u8]) -> Result<()> {
        drive::check_key(key)?;
        if key != "library.json" && !key.contains(&hash(bytes)) {
            return Err(DAMAGED.into());
        }
        let is_revision = key.starts_with("revisions/");
        let mut title = key.rsplit('/').next().ok_or(BAD)?.to_owned();
        let mut revision = None;
        if is_revision {
            let r: Value = serde_json::from_slice(bytes).map_err(|_| BAD)?;
            title = r["entry"]["name"].as_str().ok_or(BAD)?.to_owned();
            revision = Some(r);
        }
        let source = self
            .source(VERSIONS, key == "library.json")
            .await?
            .ok_or(CHANGED)?;
        let existing = self.find(&source, key).await?;
        let mut props = json!({"名称":{"title":rich(&title)},"存储键":{"rich_text":rich(key)}});
        let mut package = Value::Null;
        let mut default_cover = Value::Null;
        if let Some(r) = &revision {
            props["素材 ID"] = json!({"rich_text":rich(&uuid(&r["id"])?)});
            if let Some(digest) = r["object"].as_str() {
                let object = self
                    .find(&source, &format!("objects/{digest}.zip"))
                    .await?
                    .ok_or(DAMAGED)?;
                let id = uuid(&object["id"])?;
                if let Ok(cover) = Uuid::parse_str(&prop(&object, "封面编号")) {
                    default_cover = file_ref(&cover.to_string());
                }
                package = json!(format!("https://www.notion.so/{}", id.replace('-', "")));
                props["素材包"] = json!({"url":package});
            }
        }
        if let Some(row) = existing {
            if self.download(row, key).await? != bytes {
                return Err(DAMAGED.into());
            }
        } else {
            let filename = key.rsplit('/').next().ok_or(BAD)?;
            let mime = if key.ends_with(".zip") {
                "application/zip"
            } else {
                "application/json"
            };
            let id = self.upload(filename, mime, bytes).await?;
            let mut file = file_ref(&id);
            file["name"] = json!(filename);
            props["附件"] = json!({"files":[file]});
            let mut body = json!({"parent":{"type":"data_source_id","data_source_id":source},"properties":props});
            if key.ends_with(".zip") {
                if let Some((mime, data)) = package_cover(bytes) {
                    let ext = mime.strip_prefix("image/").ok_or(BAD)?;
                    let id = self.upload(&format!("cover.{ext}"), mime, &data).await?;
                    body["cover"] = file_ref(&id);
                    body["properties"]["封面编号"] = json!({"rich_text":rich(&id)});
                }
            }
            let created = self.post("pages", body).await?;
            if is_revision {
                let row = self
                    .read(&format!("pages/{}", uuid(&created["id"])?))
                    .await?;
                if self.download(row, key).await? != bytes {
                    return Err(DAMAGED.into());
                }
            }
        }
        if let Some(r) = revision {
            self.card(&r, &hash(bytes), package, default_cover).await?;
        }
        Ok(())
    }

    async fn cover(&self, url: &str) -> Result<Value> {
        let (mime, data) = url
            .strip_prefix("data:")
            .and_then(|s| s.split_once(";base64,"))
            .ok_or(BAD)?;
        let ext = match mime {
            "image/png" => "png",
            "image/jpeg" => "jpg",
            "image/webp" => "webp",
            "image/gif" => "gif",
            _ => return Err("Notion 不支持此封面格式".into()),
        };
        let data = STANDARD.decode(data).map_err(|_| "封面文件已损坏")?;
        let id = self.upload(&format!("cover.{ext}"), mime, &data).await?;
        Ok(file_ref(&id))
    }

    async fn card(
        &self,
        revision: &Value,
        digest: &str,
        package: Value,
        default_cover: Value,
    ) -> Result<()> {
        let source = self.source(CARDS, true).await?.ok_or(CHANGED)?;
        let id = uuid(&revision["id"])?;
        let rows = self.rows(&source, "素材 ID", json!({"equals":id})).await?;
        if rows.len() > 1 {
            return Err(EDITED.into());
        }
        if let Some(old) = rows.first() {
            if prop(old, "素材 ID") != id
                || fingerprint(&old["properties"])? != prop(old, "目录校验")
            {
                return Err(EDITED.into());
            }
            let previous = prop(old, "版本");
            if previous == digest {
                return Ok(());
            }
            if !revision["parents"]
                .as_array()
                .ok_or(BAD)?
                .iter()
                .any(|p| p == &previous)
            {
                return Err("Notion 目录已有其他版本，请先核对冲突".into());
            }
        }
        let e = &revision["entry"];
        let tags = e["tags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" · ")
            .chars()
            .take(1000)
            .collect::<String>();
        let mut p = json!({"名称":{"title":rich(e["name"].as_str().ok_or(BAD)?)},
            "素材 ID":{"rich_text":rich(&id)},"版本":{"rich_text":rich(digest)},
            "标签":{"rich_text":rich(&tags)},"分类":{"rich_text":rich(e["kind"].as_str().unwrap_or_default())},
            "素材包":{"url":package},"收藏":{"checkbox":e["favorite"].as_bool().unwrap_or(false)},
            "废纸篓":{"checkbox":e["trashed"].as_bool().unwrap_or(false)}});
        p["目录校验"] = json!({"rich_text":rich(&fingerprint(&p)?)});
        let mut body = json!({"properties":p});
        if let Some(url) = e["cover"].as_str() {
            body["cover"] = self.cover(url).await?;
        } else if !default_cover.is_null() {
            body["cover"] = default_cover;
        }
        if let Some(old) = rows.first() {
            let page = uuid(&old["id"])?;
            if body["cover"].is_null() {
                body["cover"] = Value::Null;
            }
            let current = self.read(&format!("pages/{page}")).await?;
            if current["last_edited_time"] != old["last_edited_time"]
                || fingerprint(&current["properties"])? != prop(old, "目录校验")
            {
                return Err(EDITED.into());
            }
            self.send(|| {
                self.request(Method::PATCH, &format!("pages/{page}"))
                    .json(&body)
            })
            .await?;
        } else {
            body["parent"] = json!({"type":"data_source_id","data_source_id":source});
            self.post("pages", body).await?;
        }
        Ok(())
    }
}
