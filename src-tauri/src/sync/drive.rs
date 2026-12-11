use super::{wire::valid, Target};
use reqwest::{redirect::Policy, Client, Response, StatusCode};
use serde_json::Value;
use std::{sync::OnceLock, time::Duration};
use uuid::Uuid;

pub(super) type Result<T> = std::result::Result<T, String>;
pub(super) const NETWORK: &str = "网络连接失败，本机修改已保留";
pub(super) const INVALID: &str = "同步目录或响应不完整，请重新连接";
pub(super) const KEYCHAIN: &str = "无法访问系统凭据，请重新连接";
pub(super) const MAX_BYTES: usize = 100 * 1024 * 1024;

pub(super) fn client() -> Result<Client> {
    static CLIENT: OnceLock<Result<Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            Client::builder()
                .user_agent(concat!("PersonalDesignStudio/", env!("CARGO_PKG_VERSION")))
                .redirect(Policy::none())
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(180))
                .build()
                .map_err(|_| NETWORK.into())
        })
        .clone()
}

pub(super) fn string<'a>(value: &'a Value, name: &str) -> Result<&'a str> {
    value[name]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| INVALID.into())
}

pub(super) fn revision(name: &str) -> Option<&str> {
    name.strip_suffix(".json").filter(|s| valid(s))
}

pub(super) fn check_key(key: &str) -> Result<()> {
    if key == "library.json"
        || key.strip_prefix("revisions/").and_then(revision).is_some()
        || key
            .strip_prefix("objects/")
            .and_then(|s| s.strip_suffix(".zip"))
            .is_some_and(valid)
    {
        Ok(())
    } else {
        Err(INVALID.into())
    }
}

const LIMITED: &str = "请求受限，请稍后重试。等待秒数 ";
pub(super) fn limited(seconds: u64) -> String {
    format!("{LIMITED}{}", seconds.clamp(1, 86400))
}
pub(super) fn delay(message: &str) -> Option<u64> {
    message.strip_prefix(LIMITED)?.parse().ok()
}
pub(super) async fn bytes(mut response: Response, max: usize, access: &str) -> Result<Vec<u8>> {
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok())
    };
    let retry = header("retry-after");
    if response.status() == StatusCode::TOO_MANY_REQUESTS
        || response.status() == StatusCode::FORBIDDEN
            && (retry.is_some() || header("x-ratelimit-remaining") == Some(0))
    {
        let reset = header("x-ratelimit-reset")
            .map(|v| v.saturating_sub(chrono::Utc::now().timestamp() as u64));
        return Err(limited(retry.or(reset).unwrap_or(60)));
    }
    match response.status() {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::NOT_FOUND => {
            return Err(access.into())
        }
        StatusCode::INSUFFICIENT_STORAGE => return Err("目标空间不足，请清理后重试".into()),
        status if !status.is_success() => return Err(NETWORK.into()),
        _ => {}
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| NETWORK)? {
        if chunk.len() > max - body.len() {
            return Err("远端文件过大，已停止读取".into());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

pub(super) async fn json(response: Response, access: &str) -> Result<Value> {
    serde_json::from_slice(&bytes(response, 16 * 1024 * 1024, access).await?)
        .map_err(|_| INVALID.into())
}

pub(super) fn vault(target: &Target) -> Result<keyring::Entry> {
    if !matches!(target.provider.as_str(), "github" | "onedrive") {
        return Err(KEYCHAIN.into());
    }
    let id = Uuid::parse_str(string(&target.config, "credential")?).map_err(|_| KEYCHAIN)?;
    let name = format!("PersonalDesignStudio.Sync.{}.{id}", target.provider);
    keyring::Entry::new_with_target(&name, "PersonalDesignStudio", "studio")
        .map_err(|_| KEYCHAIN.into())
}

pub(super) fn forget(target: &Target) {
    if target.provider == "onedrive" {
        super::onedrive::forget_session(target);
    }
    if let Ok(entry) = vault(target) {
        let _ = entry.delete_credential();
    }
}
