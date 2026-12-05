use std::collections::HashSet;

use serde::Deserialize;
use sha2::{Digest, Sha256};

pub const MAX_PREVIEW_BYTES: usize = 128 * 1024 * 1024;

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct PreviewManifest {
    pub version: u8,
    pub entry: String,
    #[serde(default)]
    pub cover: Option<String>,
    pub files: Vec<PreviewFile>,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct PreviewFile {
    pub path: String,
    pub bytes: usize,
    pub sha256: String,
}

impl PreviewFile {
    pub fn matches_contents(&self, contents: &[u8]) -> bool {
        contents.len() == self.bytes
            && format!("{:x}", Sha256::digest(contents)).eq_ignore_ascii_case(&self.sha256)
    }
}

pub fn decode(body: &[u8]) -> Result<PreviewManifest, serde_json::Error> {
    let manifest: PreviewManifest = serde_json::from_slice(body)?;
    if manifest.version != 1 || !manifest.entry.ends_with(".html") {
        return Err(serde::de::Error::custom("invalid preview entry"));
    }

    let mut seen = HashSet::new();
    let mut bytes = 0usize;
    for file in &manifest.files {
        if file.bytes == 0
            || !path_is_local(&file.path)
            || !seen.insert(file.path.as_str())
            || file.sha256.len() != 64
            || !file.sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(serde::de::Error::custom("invalid preview resource"));
        }
        bytes = bytes
            .checked_add(file.bytes)
            .filter(|sum| *sum <= MAX_PREVIEW_BYTES)
            .ok_or_else(|| serde::de::Error::custom("preview exceeds memory budget"))?;
    }
    if let Some(cover) = &manifest.cover {
        if !cover_path_is_local(cover) {
            return Err(serde::de::Error::custom("invalid preview cover"));
        }
    }
    if !seen.contains(manifest.entry.as_str()) {
        return Err(serde::de::Error::custom("preview entry is missing"));
    }
    Ok(manifest)
}

fn cover_path_is_local(path: &str) -> bool {
    let relative = path.strip_prefix("preview/").unwrap_or(path);
    relative.len() <= 240
        && !relative.is_empty()
        && relative.split('/').all(|segment| {
            !segment.is_empty()
                && !segment.starts_with('.')
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        })
}

fn path_is_local(path: &str) -> bool {
    let Some(relative) = path.strip_prefix("preview/") else {
        return false;
    };
    relative.len() <= 240
        && relative.split('/').all(|segment| {
            !segment.is_empty()
                && !segment.starts_with('.')
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        })
}

#[cfg(test)]
#[path = "../tests/cases/preview_manifest.rs"]
mod tests;
