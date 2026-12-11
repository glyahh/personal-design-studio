mod drive;
mod folder;
mod github;
mod notion;
mod onedrive;
mod reconcile;
mod wire;

use crate::library::{trusted, Entry, Library};
use reconcile::{Decision, Resolution, Scan};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Mutex, time::Duration};
use tauri::{Emitter, Manager, State, WebviewWindow};
use tokio::sync::{watch, Notify};
use uuid::Uuid;
type Result<T> = std::result::Result<T, String>;
const CHANGED: &str = "同步位置或素材已变化，请重新检查";
const DB: &str = "无法保存本机同步状态";
const MISSING: &str = "同步位置缺失或已更换，请重新连接";

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Input {
    provider: String,
    location: String,
    secret: String,
    client_id: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Target {
    provider: String,
    label: String,
    scope: String,
    config: serde_json::Value,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Marker {
    schema: u8,
    library_id: Uuid,
}

#[derive(Clone, Serialize, Deserialize)]
struct Binding {
    target: Target,
    marker: Marker,
}
impl Binding {
    fn scope(&self) -> String {
        wire::hash(
            format!(
                "{}:{}:{}",
                self.target.provider, self.target.scope, self.marker.library_id
            )
            .as_bytes(),
        )
    }
    async fn check(&self) -> Result<()> {
        match self.target.marker().await? {
            Some(m) if m.library_id == self.marker.library_id => Ok(()),
            _ => Err(MISSING.into()),
        }
    }
}
impl Target {
    async fn list(&self) -> Result<Vec<String>> {
        match self.provider.as_str() {
            "folder" => folder::list(self),
            "github" => github::list(self).await,
            "onedrive" => onedrive::list(self).await,
            "notion" => notion::list(self).await,
            _ => Err(MISSING.into()),
        }
    }
    async fn get(&self, k: &str) -> Result<Vec<u8>> {
        match self.provider.as_str() {
            "folder" => folder::get(self, k),
            "github" => github::get(self, k).await,
            "onedrive" => onedrive::get(self, k).await,
            "notion" => notion::get(self, k).await,
            _ => Err(MISSING.into()),
        }
    }
    async fn publish(&self, k: &str, bytes: &[u8]) -> Result<()> {
        match self.provider.as_str() {
            "folder" => folder::put(self, k, bytes),
            "github" => github::put(self, k, bytes).await,
            "onedrive" => onedrive::put(self, k, bytes).await,
            "notion" => notion::put(self, k, bytes).await,
            _ => Err(MISSING.into()),
        }?;
        if self.get(k).await? != bytes {
            return Err("远端内容核验失败".into());
        }
        Ok(())
    }
    async fn marker(&self) -> Result<Option<Marker>> {
        let b = match self.get("library.json").await {
            Err(e) if e == "missing" => return Ok(None),
            other => other?,
        };
        let marker: Marker = serde_json::from_slice(&b).map_err(|_| MISSING)?;
        if marker.schema != 2 {
            return Err("此同步库版本不受支持".into());
        }
        Ok(Some(marker))
    }
    fn forget(&self) {
        match self.provider.as_str() {
            "github" | "onedrive" => drive::forget(self),
            "notion" => notion::forget(self),
            _ => (),
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    id: String,
    name: String,
    state: &'static str,
    message: String,
}
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SyncView {
    provider: Option<String>,
    label: String,
    enabled: bool,
    phase: &'static str,
    completed: usize,
    total: usize,
    items: Vec<Item>,
    last_sync: Option<String>,
    error: String,
    epoch: u64,
    seq: u64,
}
#[derive(Clone, Default, Serialize, Deserialize)]
struct Control {
    binding: Option<Binding>,
    enabled: bool,
    epoch: u64,
    last_sync: Option<String>,
}
impl Control {
    fn view(&self) -> SyncView {
        SyncView {
            provider: self.binding.as_ref().map(|t| t.target.provider.clone()),
            label: self
                .binding
                .as_ref()
                .map(|t| t.target.label.clone())
                .unwrap_or_default(),
            enabled: self.enabled,
            phase: if self.enabled { "checking" } else { "off" },
            epoch: self.epoch,
            last_sync: self.last_sync.clone(),
            ..Default::default()
        }
    }
}
#[derive(Serialize)]
pub(crate) struct Plan {
    id: String,
    provider: String,
    label: String,
    upload: usize,
    download: usize,
    same: usize,
    conflicts: usize,
    blocked: usize,
}
struct Candidate {
    id: String,
    binding: Binding,
    new: bool,
    fingerprint: String,
    epoch: u64,
}
struct Runtime {
    control: Control,
    view: SyncView,
    plan: Option<Candidate>,
    conflicts: BTreeMap<String, String>,
}
pub(crate) struct Engine {
    inner: Mutex<Runtime>,
    connection: watch::Sender<u64>,
    generation: watch::Sender<u64>,
    pub wake: Notify,
    now: Notify,
}
impl Engine {
    pub(crate) fn open(db: &rusqlite::Connection) -> Result<Self> {
        let json: Option<String> = db
            .query_row(
                "SELECT value FROM settings WHERE key='syncControlV2'",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| DB)?;
        let control: Control = json
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Ok(Self {
            generation: watch::channel(control.epoch).0,
            inner: Mutex::new(Runtime {
                view: control.view(),
                control,
                plan: None,
                conflicts: BTreeMap::new(),
            }),
            connection: watch::channel(0).0,
            wake: Notify::new(),
            now: Notify::new(),
        })
    }
    fn state(&self) -> Result<std::sync::MutexGuard<'_, Runtime>> {
        self.inner.lock().map_err(|_| DB.into())
    }
    fn cancel(&self) -> Result<()> {
        self.connection.send_modify(|i| *i += 1);
        if let Some(plan) = self.state()?.plan.take() {
            plan.binding.target.forget()
        }
        Ok(())
    }
}
impl Runtime {
    fn emit(&mut self, window: Option<&WebviewWindow>) {
        self.view.seq += 1;
        if let Some(w) = window {
            let _ = w.emit("sync-status", &self.view);
        }
    }
    fn activate(&mut self, lib: &Library, binding: Binding, enabled: bool) -> Result<SyncView> {
        let last_sync = self
            .control
            .binding
            .as_ref()
            .filter(|old| old.scope() == binding.scope())
            .and(self.control.last_sync.clone());
        let next = Control {
            binding: Some(binding),
            enabled,
            epoch: self.control.epoch + 1,
            last_sync,
        };
        lib.set(
            "syncControlV2",
            &serde_json::to_string(&next).map_err(|_| DB)?,
        )?;
        self.control = next;
        self.conflicts.clear();
        self.view = self.control.view();
        lib.sync.generation.send_replace(self.control.epoch);
        if enabled {
            lib.sync.now.notify_one()
        }
        Ok(self.view.clone())
    }
}
pub(crate) fn save_local(
    lib: &Library,
    entry: Entry,
    expected: Option<&str>,
    local_only: bool,
) -> Result<()> {
    let mut st = lib.sync.state()?;
    let id = entry.item.id.clone();
    let trashed = entry.trashed;
    let action = if !trashed {
        None
    } else if local_only || !st.control.enabled {
        Some("hide")
    } else {
        Some("trash")
    };
    let scope = st.control.binding.as_ref().map(Binding::scope);
    lib.save_with(entry, expected, false, None, |db| {
        if !trashed {
            db.execute(
                "UPDATE sync_positions SET action=NULL WHERE id=?1 AND action IS NOT NULL",
                params![id],
            )?;
        }
        if let Some(key) = scope {
            db.execute(
                "INSERT INTO sync_positions(scope,id,action) VALUES(?1,?2,?3)
                ON CONFLICT(scope,id) DO UPDATE SET action=excluded.action",
                params![key, id, action],
            )?;
        }
        Ok(())
    })?;
    if st.control.enabled {
        st.view.phase = "checking";
        st.view.seq += 1;
        lib.sync.wake.notify_one();
    }
    Ok(())
}
fn open_url(url: &str) -> Result<()> {
    use std::os::windows::process::CommandExt;
    if !url.starts_with("https://") {
        return Err("无效授权地址".into());
    }
    std::process::Command::new("rundll32.exe")
        .args(["url.dll,FileProtocolHandler", url])
        .creation_flags(0x08000000)
        .spawn()
        .map(|_| ())
        .map_err(|_| "无法打开系统浏览器".into())
}
async fn prepare(lib: &Library, target: Target) -> Result<Plan> {
    let epoch = lib.sync.state()?.control.epoch;
    let marker = target.marker().await?;
    let new = marker.is_none();
    let binding = Binding {
        target,
        marker: marker.unwrap_or_else(|| Marker {
            schema: 2,
            library_id: Uuid::new_v4(),
        }),
    };
    let scan = Scan::load(lib, &binding, false).await?;
    if new && scan.keys.iter().any(|k| !k.starts_with("legacy-")) {
        return Err(MISSING.into());
    }
    let id = Uuid::new_v4().to_string();
    let mut p = Plan {
        id: id.clone(),
        provider: binding.target.provider.clone(),
        label: binding.target.label.clone(),
        upload: 0,
        download: 0,
        same: 0,
        conflicts: 0,
        blocked: 0,
    };
    for job in &scan.jobs {
        match job.action {
            Decision::Push => p.upload += 1,
            Decision::Pull => p.download += 1,
            Decision::Ack => p.same += 1,
            Decision::Conflict => p.conflicts += 1,
            Decision::Block(_) => p.blocked += 1,
        }
    }
    let mut st = lib.sync.state()?;
    if st.control.epoch != epoch {
        return Err(CHANGED.into());
    }
    st.plan = Some(Candidate {
        id,
        binding,
        new,
        fingerprint: scan.fingerprint,
        epoch,
    });
    Ok(p)
}

#[tauri::command]
pub(crate) async fn connect_sync(
    window: WebviewWindow,
    library: State<'_, Library>,
    mut input: Input,
) -> Result<Plan> {
    trusted(&window)?;
    let lib = &*library;
    lib.sync.cancel()?;
    let mut cancel = lib.sync.connection.subscribe();
    let cfg = crate::config::load();
    if input.client_id.trim().is_empty() {
        input.client_id = match input.provider.as_str() {
            "github" => std::env::var("STUDIO_GITHUB_CLIENT_ID")
                .ok()
                .or(cfg.github_client_id),
            "onedrive" => std::env::var("STUDIO_ONEDRIVE_CLIENT_ID")
                .ok()
                .or(cfg.onedrive_client_id),
            _ => None,
        }
        .unwrap_or_default()
    }
    let connect = async {
        match input.provider.as_str() {
            "folder" => folder::connect(&input, &lib.root).await,
            "github" => github::connect(&input, &window).await,
            "onedrive" => onedrive::connect(&input, &window).await,
            "notion" => notion::connect(&input, &window).await,
            _ => Err("请选择同步位置".into()),
        }
    };
    let target =
        tokio::select! {result=connect=>result?,_=cancel.changed()=>return Err("已取消".into())};
    let result = tokio::select! {result=prepare(lib,target.clone())=>result,_=cancel.changed()=>Err("已取消".into())};
    if result.is_err() {
        target.forget()
    }
    result
}
#[tauri::command]
pub(crate) fn cancel_sync_connection(
    window: WebviewWindow,
    library: State<'_, Library>,
) -> Result<()> {
    trusted(&window)?;
    library.sync.cancel()
}
async fn confirm(lib: &Library, id: &str) -> Result<SyncView> {
    let _lock = lib.sync_lock.lock().await;
    let cancel = lib.sync.connection.subscribe();
    let plan = lib
        .sync
        .state()?
        .plan
        .take_if(|p| p.id == id)
        .ok_or(CHANGED)?;
    let bind = &plan.binding;
    let commit = async {
        if lib.sync.state()?.control.epoch != plan.epoch {
            return Err(CHANGED.into());
        }
        if plan.new {
            if bind.target.marker().await?.is_some() {
                return Err(CHANGED.into());
            }
        } else {
            bind.check().await?
        }
        let scan = Scan::load(lib, bind, false).await?;
        if scan.fingerprint != plan.fingerprint {
            return Err(CHANGED.into());
        }
        if plan.new {
            bind.target
                .publish(
                    "library.json",
                    &serde_json::to_vec(&bind.marker).map_err(|_| DB)?,
                )
                .await?;
        }
        bind.check().await?;
        let mut confirmed = bind.clone();
        if confirmed.target.provider == "onedrive" {
            onedrive::pin(&mut confirmed.target).await?;
        }
        let mut st = lib.sync.state()?;
        if plan.epoch != st.control.epoch
            || !scan.is_current(lib)?
            || cancel.has_changed().unwrap_or(true)
        {
            return Err(CHANGED.into());
        }
        st.activate(lib, confirmed, true)
    };
    let result = commit.await;
    if result.is_err() {
        bind.target.forget()
    }
    result
}
#[tauri::command]
pub(crate) async fn confirm_sync(
    window: WebviewWindow,
    library: State<'_, Library>,
    plan_id: String,
) -> Result<SyncView> {
    trusted(&window)?;
    confirm(&library, &plan_id).await
}
#[tauri::command]
pub(crate) fn read_sync(window: WebviewWindow, library: State<'_, Library>) -> Result<SyncView> {
    trusted(&window)?;
    Ok(library.sync.state()?.view.clone())
}
#[tauri::command]
pub(crate) fn set_sync_enabled(
    window: WebviewWindow,
    library: State<'_, Library>,
    enabled: bool,
) -> Result<SyncView> {
    trusted(&window)?;
    let mut st = library.sync.state()?;
    let bind = st.control.binding.clone().ok_or("请选择同步位置")?;
    st.activate(&library, bind, enabled)
}
#[tauri::command]
pub(crate) fn sync_online(window: WebviewWindow, library: State<'_, Library>) -> Result<()> {
    trusted(&window)?;
    library.sync.now.notify_one();
    Ok(())
}

async fn run(
    lib: &Library,
    window: Option<&WebviewWindow>,
    resolution: Option<Resolution>,
) -> Result<()> {
    let _lock = lib.sync_lock.lock().await;
    let mut generation = lib.sync.generation.subscribe();
    let binding = {
        let mut state = lib.sync.state()?;
        if !state.control.enabled {
            return Ok(());
        }
        if let Some(until) = lib
            .setting(&format!(
                "syncDelay:{}",
                state.control.binding.as_ref().ok_or(MISSING)?.scope()
            ))?
            .and_then(|s| s.parse::<i64>().ok())
        {
            if until > chrono::Utc::now().timestamp() {
                let message =
                    drive::limited((until - chrono::Utc::now().timestamp()).max(1) as u64);
                state.view.phase = "attention";
                state.view.error = message.clone();
                state.emit(window);
                return Err(message);
            }
        }
        state.view.phase = "checking";
        state.view.error.clear();
        state.emit(window);
        state.control.binding.clone().ok_or(MISSING)?
    };
    let epoch = *generation.borrow();
    let result = tokio::select! {
       biased;
       _=generation.changed()=>return Ok(()),
       result=reconcile::run(lib,&binding,window,resolution,epoch)=>result,
    };
    let mut state = lib.sync.state()?;
    if state.control.epoch != epoch {
        return Ok(());
    }
    if let Err(message) = &result {
        if let Some(seconds) = drive::delay(message) {
            let until = chrono::Utc::now()
                .timestamp()
                .saturating_add(seconds as i64);
            lib.set(
                &format!("syncDelay:{}", binding.scope()),
                &until.to_string(),
            )?;
        }
        state.view.error = message.clone();
        state.view.phase = if message.contains("网络") || message.contains("连接失败") {
            "offline"
        } else {
            "attention"
        };
    } else if state.view.items.iter().any(|i| i.message.contains("网络")) {
        state.view.phase = "offline";
    } else if state.view.items.iter().any(|i| i.state != "verified") {
        state.view.phase = "attention";
    } else if state.view.phase == "running" {
        let last = Some(chrono::Utc::now().to_rfc3339());
        state.control.last_sync = last.clone();
        lib.set(
            "syncControlV2",
            &serde_json::to_string(&state.control).map_err(|_| DB)?,
        )?;
        state.view.last_sync = last;
        state.view.phase = if binding.target.provider == "folder" {
            "folder"
        } else {
            "current"
        };
    }
    state.emit(window);
    result
}
#[tauri::command]
pub(crate) async fn sync_library(window: WebviewWindow, library: State<'_, Library>) -> Result<()> {
    trusted(&window)?;
    run(&library, Some(&window), None).await
}
#[tauri::command]
pub(crate) async fn resolve_conflict(
    window: WebviewWindow,
    library: State<'_, Library>,
    id: String,
    choice: String,
    epoch: u64,
    seq: u64,
) -> Result<()> {
    trusted(&window)?;
    let expected = {
        let st = library.sync.state()?;
        if st.view.epoch != epoch || st.view.seq != seq {
            return Err(CHANGED.into());
        }
        st.conflicts.get(&id).cloned().ok_or(CHANGED)?
    };
    if !matches!(choice.as_str(), "local" | "remote" | "both") {
        return Err(CHANGED.into());
    }
    run(
        &library,
        Some(&window),
        Some(Resolution {
            id,
            choice,
            expected,
        }),
    )
    .await
}
pub(crate) fn start(window: WebviewWindow) {
    tauri::async_runtime::spawn(async move {
        let lib = window.state::<Library>();
        let mut delay = 2;
        let mut backoff = 15;
        loop {
            tokio::select! {
             _=lib.sync.now.notified()=>{},
             _=lib.sync.wake.notified()=>{
                loop{
                 tokio::select!{
                    _=lib.sync.now.notified()=>break,
                    _=lib.sync.wake.notified()=>continue,
                    _=tokio::time::sleep(Duration::from_secs(5))=>break,
                 }
                }
             },
             _=tokio::time::sleep(Duration::from_secs(delay))=>{},
            }
            let _ = run(&lib, Some(&window), None).await;
            delay = match lib.sync.state() {
                Ok(st) if drive::delay(&st.view.error).is_some() => {
                    drive::delay(&st.view.error).unwrap_or(900)
                }
                Ok(st) if st.view.phase == "offline" => {
                    let d = backoff;
                    backoff = (backoff * 2).min(900);
                    d
                }
                _ => {
                    backoff = 15;
                    900
                }
            };
        }
    });
}
