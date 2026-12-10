use std::{
    env, fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

const CONFIG_FILE: &str = "studio-config.json";

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StudioConfig {
    #[serde(default)]
    pub notion_data_source_id: Option<String>,
    #[serde(default)]
    pub assets_repository: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicStudioConfig {
    pub assets_repository: Option<String>,
}

impl StudioConfig {
    pub fn notion_data_source_id(&self) -> Option<String> {
        self.notion_data_source_id
            .as_deref()
            .and_then(checked_notion_id)
    }

    pub fn assets_repository(&self) -> Option<String> {
        self.assets_repository
            .as_deref()
            .and_then(checked_repository)
    }

    pub fn public_view(&self) -> PublicStudioConfig {
        PublicStudioConfig {
            assets_repository: self.assets_repository(),
        }
    }
}

pub fn load() -> StudioConfig {
    let mut config = read_first_existing(&candidate_paths()).unwrap_or_default();
    if let Ok(value) = env::var("STUDIO_NOTION_DATA_SOURCE_ID") {
        if !value.trim().is_empty() {
            config.notion_data_source_id = Some(value);
        }
    }
    if let Ok(value) = env::var("STUDIO_ASSETS_REPOSITORY") {
        if !value.trim().is_empty() {
            config.assets_repository = Some(value);
        }
    }
    config
}

fn candidate_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            paths.push(dir.join(CONFIG_FILE));
        }
    }
    if cfg!(debug_assertions) {
        if let Ok(cwd) = env::current_dir() {
            paths.push(cwd.join(CONFIG_FILE));
            if let Some(parent) = cwd.parent() {
                paths.push(parent.join(CONFIG_FILE));
            }
        }
    }
    paths
}

fn read_first_existing(paths: &[PathBuf]) -> Option<StudioConfig> {
    for path in paths {
        if let Some(config) = read_file(path) {
            return Some(config);
        }
    }
    None
}

fn read_file(path: &Path) -> Option<StudioConfig> {
    parse_config(&fs::read(path).ok()?)
}

fn parse_config(raw: &[u8]) -> Option<StudioConfig> {
    if let Some((little_endian, bytes)) = raw
        .strip_prefix(&[0xff, 0xfe])
        .map(|bytes| (true, bytes))
        .or_else(|| raw.strip_prefix(&[0xfe, 0xff]).map(|bytes| (false, bytes)))
    {
        if bytes.len() % 2 != 0 {
            return None;
        }
        let decode_pair = if little_endian {
            u16::from_le_bytes
        } else {
            u16::from_be_bytes
        };
        let units: Vec<_> = bytes
            .chunks_exact(2)
            .map(|pair| decode_pair([pair[0], pair[1]]))
            .collect();
        return serde_json::from_str(&String::from_utf16(&units).ok()?).ok();
    }

    serde_json::from_slice(raw.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(raw)).ok()
}

pub fn checked_notion_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if !(32..=36).contains(&trimmed.len()) {
        return None;
    }
    let hex_count = trimmed
        .bytes()
        .filter(|byte| byte.is_ascii_hexdigit())
        .count();
    let valid_chars = trimmed
        .bytes()
        .all(|byte| byte.is_ascii_hexdigit() || byte == b'-');
    if !valid_chars || hex_count != 32 {
        return None;
    }
    Some(trimmed.to_ascii_lowercase())
}

pub fn checked_repository(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let (owner, repo) = trimmed.split_once('/')?;
    if repo.contains('/') {
        return None;
    }
    if !valid_repo_segment(owner) || !valid_repo_segment(repo) {
        return None;
    }
    Some(format!("{owner}/{repo}"))
}

fn valid_repo_segment(segment: &str) -> bool {
    (1..=100).contains(&segment.len())
        && segment != "."
        && segment != ".."
        && !segment.contains("..")
        && segment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_bom_prefixed_config_written_by_windows_editors() {
        let json = r#"{"assetsRepository":"example-org/design-assets"}"#;
        let utf8 = [b"\xef\xbb\xbf", json.as_bytes()].concat();
        let mut utf16 = vec![0xff, 0xfe];
        utf16.extend(json.encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(
            parse_config(&utf8).unwrap().assets_repository().as_deref(),
            Some("example-org/design-assets")
        );
        assert_eq!(parse_config(&utf8), parse_config(&utf16));
        utf16.push(0);
        assert!(parse_config(&utf16).is_none());
    }

    #[test]
    fn validates_notion_data_source_ids() {
        assert_eq!(
            checked_notion_id("01234567-89ab-cdef-0123-456789abcdef").as_deref(),
            Some("01234567-89ab-cdef-0123-456789abcdef")
        );
        assert_eq!(
            checked_notion_id("0123456789ABCDEF0123456789abcdef").as_deref(),
            Some("0123456789abcdef0123456789abcdef")
        );
        assert_eq!(checked_notion_id("../evil"), None);
        assert_eq!(checked_notion_id("not-a-uuid"), None);
    }

    #[test]
    fn validates_github_repositories() {
        assert_eq!(
            checked_repository("example-org/design-assets").as_deref(),
            Some("example-org/design-assets")
        );
        assert_eq!(checked_repository("example-org/design-assets/extra"), None);
        assert_eq!(checked_repository("../owner/repo"), None);
        assert_eq!(checked_repository("owner/.."), None);
        assert_eq!(checked_repository("only-owner"), None);
    }
}
