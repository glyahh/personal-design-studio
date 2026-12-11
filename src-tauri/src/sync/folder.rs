use super::{Input, Target};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const IO: &str = "同步文件夹不可用，请检查磁盘和读写权限";
const WRONG: &str = "请选择独立的同步目录，不能使用客户端或本机素材库目录";

pub(super) async fn connect(input: &Input, local: &Path) -> Result<Target, String> {
    let selected = if input.location.trim().is_empty() {
        rfd::AsyncFileDialog::new()
            .set_title("选择同步文件夹")
            .pick_folder()
            .await
            .ok_or("已取消")?
            .path()
            .to_owned()
    } else {
        PathBuf::from(input.location.trim())
    };
    target(&selected, local)
}

fn target(path: &Path, local: &Path) -> Result<Target, String> {
    if !path.is_absolute() || !path.is_dir() {
        return Err(IO.into());
    }
    let parent = path.canonicalize().map_err(|_| IO)?;
    let base = parent.join("Personal Design Studio");
    for d in [
        Some(local.to_owned()),
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_owned)),
    ]
    .into_iter()
    .flatten()
    {
        let real = d.canonicalize().map_err(|_| IO)?;
        if parent.starts_with(&real) || real.starts_with(&base) {
            return Err(WRONG.into());
        }
    }
    let label = path.to_string_lossy().into_owned();
    let scope = parent.to_str().ok_or(IO)?.to_owned();
    let t = Target {
        provider: "folder".into(),
        label,
        scope,
        config: serde_json::Value::Null,
    };
    root(&t, false)?;
    Ok(t)
}

fn child(parent: &Path, name: &str, create: bool) -> Result<PathBuf, String> {
    let p = parent.join(name);
    if create && !p.exists() {
        fs::create_dir(&p).map_err(|_| IO)?;
    }
    match p.symlink_metadata() {
        Ok(m) if m.is_dir() && !m.is_symlink() && p.canonicalize().map_err(|_| IO)? == p => Ok(p),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !create => Ok(p),
        _ => Err(IO.into()),
    }
}

fn root(target: &Target, create: bool) -> Result<PathBuf, String> {
    let parent = Path::new(&target.scope);
    if !parent.is_dir() || parent.canonicalize().map_err(|_| IO)? != parent {
        return Err(IO.into());
    }
    child(parent, "Personal Design Studio", create)
}

fn location(t: &Target, key: &str, create: bool) -> Result<PathBuf, String> {
    let base = root(t, create)?;
    if key == "library.json" {
        return Ok(base.join(key));
    }
    let (dir, file) = key.split_once('/').ok_or(IO)?;
    if !matches!(dir, "objects" | "revisions")
        || file.contains(['/', '\\', ':'])
        || file.starts_with('.')
    {
        return Err(IO.into());
    }
    Ok(child(&base, dir, create)?.join(file))
}
pub(super) fn list(t: &Target) -> Result<Vec<String>, String> {
    let base = root(t, false)?;
    let path = child(&base, "revisions", false)?;
    if !path.try_exists().map_err(|_| IO)? {
        return Ok(Vec::new());
    }
    let mut ids = Vec::new();
    for item in fs::read_dir(path).map_err(|_| IO)? {
        let file = item.map_err(|_| IO)?.file_name();
        if let Some(k) = file.to_str().and_then(|s| s.strip_suffix(".json")) {
            ids.push(k.to_owned())
        }
    }
    Ok(ids)
}
pub(super) fn get(t: &Target, key: &str) -> Result<Vec<u8>, String> {
    let path = location(t, key, false)?;
    let meta = path.symlink_metadata().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            "missing"
        } else {
            IO
        }
    })?;
    if !meta.is_file()
        || meta.is_symlink()
        || meta.len() > 192 * 1024 * 1024
        || path.canonicalize().map_err(|_| IO)? != path
    {
        return Err(IO.into());
    }
    fs::read(path).map_err(|_| IO.into())
}
pub(super) fn put(t: &Target, key: &str, bytes: &[u8]) -> Result<(), String> {
    let dst = location(t, key, true)?;
    if !dst.try_exists().map_err(|_| IO)? {
        let mut tmp = tempfile::Builder::new()
            .suffix(".part")
            .tempfile_in(dst.parent().ok_or(IO)?)
            .map_err(|_| IO)?;
        tmp.write_all(bytes)
            .and_then(|_| tmp.as_file().sync_all())
            .map_err(|_| IO)?;
        match tmp.persist_noclobber(&dst) {
            Ok(_) => return Ok(()),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(_) => return Err(IO.into()),
        }
    }
    if get(t, key)? == bytes {
        Ok(())
    } else {
        Err("同步文件已改变，请重新检查".into())
    }
}
