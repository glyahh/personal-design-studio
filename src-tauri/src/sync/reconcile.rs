use super::{
    wire::{self, hash, Revision},
    Binding, Item, Library, Result, WebviewWindow, CHANGED, DB, MISSING,
};
use crate::library::Record;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub(super) struct Resolution {
    pub id: String,
    pub choice: String,
    pub expected: String,
}
pub(super) enum Decision {
    Push,
    Pull,
    Ack,
    Conflict,
    Block(String),
}
pub(super) struct Job {
    id: String,
    local: Option<Record>,
    heads: Vec<String>,
    pub action: Decision,
    attempt: Option<String>,
}
impl Job {
    fn stamp(&self) -> String {
        format!(
            "{}:{:?}",
            self.local
                .as_ref()
                .map(|r| r.revision.as_str())
                .unwrap_or(""),
            self.heads
        )
    }
    fn state(&self, scan: &Scan) -> Item {
        let name = self
            .local
            .as_ref()
            .map(|r| r.entry.item.name.clone())
            .or_else(|| {
                self.heads
                    .first()
                    .map(|h| scan.history[h].entry.name.clone())
            })
            .unwrap_or_default();
        Item {
            id: self.id.clone(),
            name,
            state: "queued",
            message: String::new(),
        }
    }
}
pub(super) struct Scan {
    pub fingerprint: String,
    pub keys: BTreeSet<String>,
    pub jobs: Vec<Job>,
    history: BTreeMap<String, Revision>,
    local_versions: BTreeMap<String, String>,
}
#[derive(Default)]
struct Position {
    head: Option<String>,
    digest: Option<String>,
    action: Option<String>,
    attempt: Option<String>,
}
fn position(lib: &Library, scope: &str, id: &str) -> Result<Position> {
    lib.with_db(|db| {
        db.query_row(
            "SELECT head,digest,action,attempt FROM sync_positions WHERE scope=?1 AND id=?2",
            params![scope, id],
            |r| {
                Ok(Position {
                    head: r.get(0)?,
                    digest: r.get(1)?,
                    action: r.get(2)?,
                    attempt: r.get(3)?,
                })
            },
        )
        .optional()
    })
    .map(Option::unwrap_or_default)
}

fn decide(
    local: Option<&Record>,
    heads: &[String],
    history: &BTreeMap<String, Revision>,
    pos: &Position,
) -> Result<Decision> {
    let content = local
        .map(|r| Revision::from_local(&r.entry)?.digest())
        .transpose()?;
    if heads.len() > 1 {
        return Ok(Decision::Conflict);
    }
    let Some(head) = heads.first() else {
        return if pos.head.is_some() {
            Err(MISSING.into())
        } else {
            Ok(Decision::Push)
        };
    };
    let remote = &history[head];
    let Some(digest) = content else {
        return Ok(Decision::Pull);
    };
    if remote.digest()? == digest {
        return Ok(Decision::Ack);
    }
    if pos.head.as_ref() == Some(head) || pos.attempt.as_ref() == Some(head) {
        return Ok(Decision::Push);
    }
    if pos.digest.as_ref() == Some(&digest) {
        return Ok(Decision::Pull);
    }
    Ok(Decision::Conflict)
}

fn versions(records: &BTreeMap<String, Record>) -> BTreeMap<String, String> {
    records
        .iter()
        .map(|(id, r)| (id.clone(), r.revision.clone()))
        .collect()
}
fn snapshot(lib: &Library) -> Result<BTreeMap<String, Record>> {
    Ok(lib
        .records()?
        .into_iter()
        .map(|r| (r.entry.item.id.clone(), r))
        .collect())
}
impl Scan {
    pub fn is_current(&self, lib: &Library) -> Result<bool> {
        Ok(self.local_versions == versions(&snapshot(lib)?))
    }
    pub async fn load(lib: &Library, binding: &Binding, approved: bool) -> Result<Self> {
        let scope = binding.scope();
        let mut keys: BTreeSet<_> = binding.target.list().await?.into_iter().collect();
        let mut history = BTreeMap::new();
        let mut heads = BTreeMap::<String, BTreeSet<String>>::new();
        for k in &keys {
            if !wire::valid(k) {
                return Err(MISSING.into());
            }
            let cache = lib.root.join("sync-cache").join(k);
            let bytes = match if binding.target.provider == "folder" {
                Err(std::io::ErrorKind::NotFound.into())
            } else {
                std::fs::read(&cache)
            } {
                Ok(bytes) if hash(&bytes) == *k => bytes,
                _ => {
                    let data = binding.target.get(&format!("revisions/{k}.json")).await?;
                    if approved
                        && binding.target.provider != "folder"
                        && hash(&data) == *k
                        && data.len() <= 5 * 1024 * 1024
                    {
                        let _ = std::fs::create_dir_all(lib.root.join("sync-cache"));
                        let _ = std::fs::write(cache, &data);
                    }
                    data
                }
            };
            let rev = Revision::decode(&bytes, k)?;
            heads.entry(rev.id.clone()).or_default().insert(k.clone());
            history.insert(k.clone(), rev);
        }
        for rev in history.values() {
            for parent in &rev.parents {
                if history.get(parent).is_none_or(|p| p.id != rev.id) {
                    return Err("远端版本尚未到齐，请稍后再试".into());
                }
                if let Some(set) = heads.get_mut(&rev.id) {
                    set.remove(parent);
                }
            }
        }
        if binding.target.provider == "github" {
            for (mut entry, files) in
                super::github::legacy(&binding.target, |id| heads.contains_key(id)).await?
            {
                if heads.contains_key(&entry.item.id) || entry.trashed {
                    continue;
                }
                if let Some(pack) = files {
                    let key = if approved {
                        lib.stage(&pack)?
                    } else {
                        hash(&serde_json::to_vec(&pack).map_err(|_| DB)?)
                    };
                    if Some(&key) != entry.version_key.as_ref() {
                        return Err(MISSING.into());
                    }
                } else if entry.version_key.is_some() {
                    return Err(MISSING.into());
                }
                entry.review = None;
                let rev = Revision::from_local(&entry)?;
                let k = rev.digest()?;
                keys.insert(format!("legacy-{k}"));
                heads.entry(rev.id.clone()).or_default().insert(k.clone());
                history.insert(k, rev);
            }
        }
        let mut records = snapshot(lib)?;
        let local_versions = versions(&records);
        let fingerprint = hash(&serde_json::to_vec(&(&keys, &local_versions)).map_err(|_| DB)?);
        let ids: BTreeSet<_> = records.keys().chain(heads.keys()).cloned().collect();
        let mut jobs = Vec::new();
        for id in ids {
            let local = records.remove(&id);
            let pos = position(lib, &scope, &id)?;
            let heads: Vec<_> = heads.remove(&id).unwrap_or_default().into_iter().collect();
            if let Some(r) = local.as_ref().filter(|r| r.entry.trashed) {
                // A trash flag is global to this machine. Only an explicit intent belongs to this target.
                let requested = pos.action.as_deref() == Some("trash")
                    && (pos.head.is_some() || pos.attempt.is_some());
                let remote_restored = pos.action.is_none()
                    && pos
                        .head
                        .as_ref()
                        .is_some_and(|k| history.get(k).is_some_and(|prev| prev.entry.trashed))
                    && heads.first() != pos.head.as_ref();
                if !requested && !remote_restored {
                    continue;
                }
                if remote_restored
                    && Revision::from_local(&r.entry).and_then(|v| v.digest()).ok() != pos.digest
                {
                    continue;
                }
            }
            let mut action =
                decide(local.as_ref(), &heads, &history, &pos).unwrap_or_else(Decision::Block);
            if !approved && matches!(action, Decision::Push) {
                if let Some(key) = local.as_ref().and_then(|r| r.entry.version_key.as_deref()) {
                    if let Err(reason) = lib.pack(key).and_then(|files| wire::validate(&files)) {
                        action = Decision::Block(reason);
                    }
                }
            }
            jobs.push(Job {
                id,
                local,
                heads,
                action,
                attempt: pos.attempt,
            });
        }
        Ok(Self {
            fingerprint,
            keys,
            jobs,
            history,
            local_versions,
        })
    }
}

fn mark(
    db: &Connection,
    scope: &str,
    id: &str,
    head: &str,
    digest: &str,
    reset: bool,
) -> rusqlite::Result<()> {
    db.execute("INSERT INTO sync_positions(scope,id,head,digest) VALUES(?1,?2,?3,?4) ON CONFLICT(scope,id) DO UPDATE SET head=excluded.head,digest=excluded.digest,attempt=NULL,action=CASE WHEN ?5 THEN NULL ELSE action END",params![scope,id,head,digest,reset])?;
    Ok(())
}
struct Batch<'a> {
    lib: &'a Library,
    binding: &'a Binding,
    scope: String,
    epoch: u64,
    scan: &'a Scan,
}
impl Batch<'_> {
    fn current(&self, job: &Job) -> Result<()> {
        if *self.lib.sync.generation.borrow() != self.epoch
            || self.lib.lookup(&job.id)?.as_ref().map(|r| &r.revision)
                != job.local.as_ref().map(|r| &r.revision)
        {
            return Err(CHANGED.into());
        }
        Ok(())
    }
    async fn ensure_pack(&self, rev: &Revision) -> Result<()> {
        if let Some(key) = &rev.package {
            let missing = self.lib.pack(key).is_err();
            if missing || (self.binding.target.provider == "folder" && rev.object.is_some()) {
                let obj = rev.object.as_ref().ok_or(MISSING)?;
                let b = self
                    .binding
                    .target
                    .get(&format!("objects/{obj}.zip"))
                    .await?;
                if hash(&b) != *obj {
                    return Err("素材包摘要不匹配".into());
                }
                if missing {
                    wire::unpack(self.lib, &b, key)?;
                }
            }
        }
        Ok(())
    }
    async fn push(&self, job: &Job, mut rev: Revision) -> Result<String> {
        let target = &self.binding.target;
        rev.parents = job
            .heads
            .iter()
            .filter(|k| !self.scan.keys.contains(&format!("legacy-{k}")))
            .cloned()
            .collect();
        if let Some(key) = &rev.package {
            rev.object = job
                .heads
                .iter()
                .filter_map(|k| self.scan.history.get(k))
                .find(|r| r.package == rev.package)
                .and_then(|r| r.object.clone());
            if rev.object.is_none() {
                let b = wire::archive(self.lib, key)?;
                let obj = hash(&b);
                self.current(job)?;
                target.publish(&format!("objects/{obj}.zip"), &b).await?;
                rev.object = Some(obj);
            }
        }
        let bytes = serde_json::to_vec(&rev).map_err(|_| DB)?;
        if bytes.len() > 5 * 1024 * 1024 {
            return Err("素材信息过大".into());
        }
        let head = hash(&bytes);
        self.current(job)?;
        self.lib.with_db(|db|db.execute("INSERT INTO sync_positions(scope,id,attempt) VALUES(?1,?2,?3) ON CONFLICT(scope,id) DO UPDATE SET attempt=excluded.attempt",params![self.scope,job.id,head]))?;
        target
            .publish(&format!("revisions/{head}.json"), &bytes)
            .await?;
        Ok(head)
    }
    async fn process(&self, job: &Job, choice: Option<&str>) -> Result<()> {
        self.current(job)?;
        let old = job.local.as_ref();
        let local = || Revision::from_local(&old.ok_or(CHANGED)?.entry);
        let remote = || -> Result<Revision> {
            self.scan
                .history
                .get(job.heads.last().ok_or(CHANGED)?)
                .cloned()
                .ok_or(CHANGED.into())
        };
        let mut pull = false;
        let (rev, upload) = match &job.action {
            Decision::Block(msg) => return Err(msg.clone()),
            Decision::Ack => (remote()?, false),
            Decision::Pull => {
                pull = true;
                (remote()?, false)
            }
            Decision::Push => (local()?, true),
            Decision::Conflict => match choice {
                Some("both") => {
                    let mut copies: Vec<_> = job
                        .heads
                        .iter()
                        .map(|k| self.scan.history[k].clone())
                        .collect();
                    if let Ok(r) = local() {
                        copies.push(r)
                    }
                    let selected = copies.remove(0);
                    let mut seen = BTreeSet::from([selected.digest()?]);
                    for other in copies {
                        if !seen.insert(other.digest()?) {
                            continue;
                        }
                        self.ensure_pack(&other).await?;
                        self.current(job)?;
                        let mut entry = other.restore(None);
                        let d = hash(
                            format!("{}:{}:{}", self.scope, job.id, other.digest()?).as_bytes(),
                        );
                        entry.item.id = Uuid::parse_str(&d[..32]).map_err(|_| DB)?.to_string();
                        entry.item.name = format!(
                            "{} (副本)",
                            entry.item.name.chars().take(248).collect::<String>()
                        );
                        entry.trashed = false;
                        if self.lib.lookup(&entry.item.id)?.is_none() {
                            self.lib.save(entry, None, false, None)?;
                            self.lib.sync.wake.notify_one();
                        }
                    }
                    pull = true;
                    (selected, true)
                }
                Some("local") => (local()?, true),
                Some("remote") => {
                    pull = true;
                    (remote()?, true)
                }
                _ => return Err("请处理版本冲突".into()),
            },
        };
        self.ensure_pack(&rev).await?;
        let legacy = job
            .heads
            .iter()
            .any(|k| self.scan.keys.contains(&format!("legacy-{k}")));
        let head = if upload || legacy {
            self.push(job, rev.clone()).await?
        } else {
            let key = job.heads.first().ok_or(CHANGED)?;
            if job.attempt.as_ref() == Some(key) && self.binding.target.provider == "notion" {
                self.binding
                    .target
                    .publish(
                        &format!("revisions/{key}.json"),
                        &serde_json::to_vec(&rev).map_err(|_| DB)?,
                    )
                    .await?;
            }
            key.clone()
        };
        let digest = rev.digest()?;
        let guard = self.lib.sync.state()?;
        if guard.control.epoch != self.epoch {
            return Err(CHANGED.into());
        }
        if pull {
            self.current(job)?;
            let entry = rev.restore(old.map(|r| &r.entry));
            self.lib
                .save_with(entry, old.map(|r| r.revision.as_str()), false, None, |db| {
                    mark(db, &self.scope, &job.id, &head, &digest, true)
                })?;
        } else {
            let same = self.current(job).is_ok();
            self.lib
                .with_db(|db| mark(db, &self.scope, &job.id, &head, &digest, same))?;
            if !same {
                return Err(CHANGED.into());
            }
        }
        Ok(())
    }
}

pub(super) async fn run(
    lib: &Library,
    binding: &Binding,
    window: Option<&WebviewWindow>,
    resolution: Option<Resolution>,
    epoch: u64,
) -> Result<()> {
    binding.check().await?;
    let scan = Scan::load(lib, binding, true).await?;
    let batch = Batch {
        lib,
        binding,
        scope: binding.scope(),
        epoch,
        scan: &scan,
    };
    if let Some(r) = &resolution {
        if !scan.jobs.iter().any(|j| {
            j.id == r.id && matches!(j.action, Decision::Conflict) && j.stamp() == r.expected
        }) {
            return Err(CHANGED.into());
        }
    }
    {
        let mut st = lib.sync.state()?;
        if st.control.epoch != epoch || !scan.is_current(lib)? {
            return Err(CHANGED.into());
        }
        st.conflicts.clear();
        st.view.items = scan.jobs.iter().map(|j| j.state(&scan)).collect();
        st.view.total = scan.jobs.len();
        st.view.completed = 0;
        st.view.phase = "running";
        st.emit(window);
    }
    for (index, job) in scan.jobs.iter().enumerate() {
        {
            let mut st = lib.sync.state()?;
            if st.control.epoch != epoch {
                return Err(CHANGED.into());
            }
            st.view.items[index].state = "transferring";
            st.emit(window);
        }
        let choice = resolution
            .as_ref()
            .filter(|r| r.id == job.id)
            .map(|r| r.choice.as_str());
        let result = batch.process(job, choice).await;
        if let Err(e) = &result {
            if super::drive::delay(e).is_some() || e.contains("网络") {
                return Err(e.clone());
            }
        }
        let mut st = lib.sync.state()?;
        if st.control.epoch != epoch {
            return Err(CHANGED.into());
        }
        match result {
            Ok(()) => {
                st.view.items[index].state = "verified";
                st.view.completed += 1;
            }
            Err(e) => {
                if matches!(job.action, Decision::Conflict) {
                    st.conflicts.insert(job.id.clone(), job.stamp());
                    st.view.items[index].state = "conflict";
                } else {
                    st.view.items[index].state = "blocked";
                }
                st.view.items[index].message = e;
            }
        }
        st.emit(window);
    }
    Ok(())
}
