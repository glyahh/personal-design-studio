use crate::{
    asset_preview::{self, Package},
    catalog::CatalogItem,
    library::{Entry, Library},
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    io::{Cursor, Read, Write},
};
use uuid::Uuid;

pub(super) fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub(super) fn valid(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

const BAD: &str = "素材包不完整或校验失败";
const REVIEW: &str = "包含未声明的附件或私密信息，请检查素材包";
const LIMIT: usize = 192 * 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Fields {
    pub name: String,
    kind: String,
    status: String,
    tags: Vec<String>,
    technology: Vec<String>,
    rating: Option<f64>,
    favorite: bool,
    license: String,
    link: Option<String>,
    cover: Option<String>,
    pub trashed: bool,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Revision {
    pub schema: u8,
    pub id: String,
    pub parents: Vec<String>,
    pub entry: Fields,
    pub object: Option<String>,
    pub package: Option<String>,
}

fn safe_link(value: &str) -> Result<String, String> {
    let url = url::Url::parse(value).map_err(|_| REVIEW)?;
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query_pairs().any(|(k, _)| {
            [
                "token",
                "secret",
                "password",
                "signature",
                "access_key",
                "api_key",
                "apikey",
                "auth",
                "credential",
                "signed",
                "sig",
            ]
            .iter()
            .any(|p| k.to_ascii_lowercase().contains(p))
        })
    {
        return Err(REVIEW.into());
    }
    Ok(value.to_owned())
}
impl Revision {
    pub fn from_local(local: &Entry) -> Result<Self, String> {
        let i = &local.item;
        if local.version_key.is_none() && i.version.is_some() {
            return Err("等待补全素材包".into());
        }
        let link = if local.version_key.is_none() && i.notion_url.is_empty() {
            i.original_url.as_deref().map(safe_link).transpose()?
        } else {
            None
        };
        if local.version_key.is_none() && link.is_none() && local.cover.is_none() {
            return Err("缺少可同步的文件或链接".into());
        }
        Ok(Self {
            schema: 2,
            id: i.id.clone(),
            parents: Vec::new(),
            entry: Fields {
                name: i.name.clone(),
                kind: i.kind.clone(),
                status: i.status.clone(),
                tags: i.tags.clone(),
                technology: i.technology.clone(),
                rating: i.rating,
                favorite: i.favorite,
                license: i.license.clone(),
                link,
                cover: local.cover.clone(),
                trashed: local.trashed,
            },
            object: None,
            package: local.version_key.clone(),
        })
    }
    pub fn digest(&self) -> Result<String, String> {
        serde_json::to_vec(&(&self.id, &self.entry, &self.package))
            .map(|b| hash(&b))
            .map_err(|_| BAD.into())
    }
    pub fn decode(bytes: &[u8], key: &str) -> Result<Self, String> {
        if bytes.len() > 5 * 1024 * 1024 || hash(bytes) != key {
            return Err(BAD.into());
        }
        let rev: Self = serde_json::from_slice(bytes).map_err(|_| BAD)?;
        if rev.schema != 2
            || Uuid::parse_str(&rev.id).is_err()
            || rev.parents.iter().any(|p| !valid(p))
            || rev.object.is_some() != rev.package.is_some()
            || rev.object.iter().chain(&rev.package).any(|p| !valid(p))
        {
            return Err(BAD.into());
        }
        if let Some(link) = rev.entry.link.as_deref() {
            safe_link(link)?;
        }
        if rev.object.is_none() && rev.entry.cover.is_none() && rev.entry.link.is_none() {
            return Err(BAD.into());
        }
        Ok(rev)
    }
    pub fn restore(&self, old: Option<&Entry>) -> Entry {
        let f = &self.entry;
        Entry {
            item: CatalogItem {
                id: self.id.clone(),
                name: f.name.clone(),
                kind: f.kind.clone(),
                status: f.status.clone(),
                tags: f.tags.clone(),
                technology: f.technology.clone(),
                rating: f.rating,
                favorite: f.favorite,
                license: f.license.clone(),
                original_url: f.link.clone().or_else(|| {
                    old.filter(|_| self.package.is_some())
                        .and_then(|r| r.item.original_url.clone())
                }),
                notion_url: old.map(|r| r.item.notion_url.clone()).unwrap_or_default(),
                last_edited: chrono::Utc::now().to_rfc3339(),
                version: None,
            },
            version_key: self.package.clone(),
            review: old.and_then(|r| r.review.clone()),
            cover: f.cover.clone(),
            trashed: f.trashed,
        }
    }
}

pub(super) fn validate(files: &Package) -> Result<(), String> {
    let manifest = asset_preview::validate_package(files).map_err(|_| BAD)?;
    let raw: serde_json::Value = serde_json::from_slice(
        &asset_preview::file_bytes(files, "manifest.json", 256 * 1024).map_err(|_| BAD)?,
    )
    .map_err(|_| BAD)?;
    let mut allowed = BTreeSet::from(["manifest.json", "src/entry.html", "cover.webp"]);
    allowed.extend(manifest.files.iter().map(|f| f.path.as_str()));
    allowed.extend(manifest.variants.iter().map(|v| v.snippet.path.as_str()));
    allowed.extend(manifest.cover.as_deref());
    allowed.extend(raw["license"].as_str());
    if let Some(src) = raw["source"].as_array() {
        allowed.extend(
            src.iter()
                .filter_map(|s| s.as_str())
                .filter(|p| p.starts_with("src/")),
        )
    }
    if files.keys().any(|name| {
        !allowed.contains(name.as_str())
            || !asset_preview::valid_member(name)
            || name.to_ascii_lowercase().ends_with("studio-config.json")
    }) {
        return Err(REVIEW.into());
    }
    Ok(())
}
pub(super) fn archive(lib: &Library, key: &str) -> Result<Vec<u8>, String> {
    let files = lib.pack(key)?;
    validate(&files)?;
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .last_modified_time(zip::DateTime::default())
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in files {
        let b = STANDARD.decode(data).map_err(|_| BAD)?;
        if [
            b"-----BEGIN PRIVATE KEY-----".as_slice(),
            b"-----BEGIN RSA PRIVATE KEY-----",
            b"-----BEGIN OPENSSH PRIVATE KEY-----",
        ]
        .iter()
        .any(|v| b.windows(v.len()).any(|w| w == *v))
        {
            return Err(REVIEW.into());
        }
        zip.start_file(name, options).map_err(|_| BAD)?;
        zip.write_all(&b).map_err(|_| BAD)?;
    }
    let b = zip.finish().map_err(|_| BAD)?.into_inner();
    if b.len() > LIMIT {
        return Err("素材包过大".into());
    }
    Ok(b)
}
pub(super) fn unpack(lib: &Library, bytes: &[u8], key: &str) -> Result<(), String> {
    if bytes.len() > LIMIT {
        return Err(BAD.into());
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| BAD)?;
    if zip.len() > 1024 {
        return Err(BAD.into());
    }
    let mut files = Package::new();
    let mut budget = LIMIT;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|_| BAD)?;
        if !f.is_file()
            || f.is_symlink()
            || f.size() > budget as u64
            || !asset_preview::valid_member(f.name())
            || files.contains_key(f.name())
        {
            return Err(BAD.into());
        }
        let mut b = Vec::new();
        (&mut f)
            .take(budget as u64 + 1)
            .read_to_end(&mut b)
            .map_err(|_| BAD)?;
        budget = budget.checked_sub(b.len()).ok_or(BAD)?;
        files.insert(f.name().to_owned(), STANDARD.encode(b));
    }
    validate(&files)?;
    if hash(&serde_json::to_vec(&files).map_err(|_| BAD)?) != key || lib.stage(&files)? != key {
        return Err(BAD.into());
    }
    Ok(())
}
