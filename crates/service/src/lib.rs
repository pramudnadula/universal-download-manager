//! Ties the policy, database and engine together. The desktop app and the
//! browser link both use this type, so the same rules apply to each of them.

pub mod assistant;
pub mod categories;
mod media;
pub mod options;
pub mod schedule;
pub mod site_rules;
mod sites;
mod tool;

pub use options::{Choice, Found, Options};
use serde::{Deserialize, Serialize};
pub use sites::{LinkKind, Lookup, SiteInfo};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::{Notify, broadcast};
use tokio_util::sync::CancellationToken;
pub use tool::{Save, ToolsState, Websites};
use udm_core::{
    DownloadId, DownloadKind, DownloadState, Part, names,
    policy::{self, Candidate, PolicyContext, Verdict},
};
use udm_engine::{EngineError, HttpEngine, Limiter, Meta, Observer, Request, Saved, Tuning};
pub use udm_media::Pick;
pub use udm_store::{CategoryRule, Destination, LibraryItem, Schedule, Store, StoreError};
use udm_store::{Download, NewDownload, now_ms};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub max_active: usize,
    pub connections: usize,
    /// Bytes per second. Zero means unlimited.
    pub speed_limit_bps: u64,
    pub blocked_hosts: Vec<String>,
    pub verify_library: bool,
    /// Highest video height to choose for streams. `None` takes the best.
    pub max_height: Option<u64>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            max_active: 3,
            connections: 4,
            speed_limit_bps: 0,
            blocked_hosts: vec![],
            verify_library: true,
            max_height: None,
        }
    }
}
impl Settings {
    fn cleaned(mut self) -> Self {
        self.max_active = self.max_active.clamp(1, 10);
        self.connections = self.connections.clamp(1, 8);
        self.blocked_hosts.iter_mut().for_each(|h| *h = h.trim().to_ascii_lowercase());
        self.blocked_hosts.retain(|h| !h.is_empty());
        self
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AddOptions {
    pub destination_id: Option<i64>,
    pub name: Option<String>,
    pub private_address_confirmed: bool,
    pub start_paused: bool,
    pub schedule_id: Option<i64>,
    /// Highest video height for this download. `None` uses the setting.
    pub max_height: Option<u64>,
    /// What the user picked from the list of options.
    pub pick: Option<Pick>,
    /// Add it even if the same media is already on the list.
    pub allow_duplicate: bool,
    /// The website itself started this download in the browser, for example
    /// with its own Download button.
    #[serde(skip)]
    pub offered_by_site: bool,
    /// The same key never creates a second download.
    #[serde(skip)]
    pub request_key: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Added {
    Accepted {
        id: DownloadId,
    },
    NotAllowed {
        verdict: Verdict,
    },
    /// The same media, with the same choice, is already there.
    Duplicate {
        id: DownloadId,
        name: String,
        finished: bool,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Qualities {
    /// Video heights, best first. Empty when there is nothing to choose.
    Found {
        heights: Vec<u64>,
    },
    NotAllowed {
        verdict: Verdict,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub id: DownloadId,
    pub name: String,
    pub kind: DownloadKind,
    pub state: DownloadState,
    pub site: String,
    pub folder: String,
    pub path: String,
    pub total: Option<u64>,
    pub received: u64,
    pub error_code: Option<String>,
    pub error_detail: Option<String>,
    pub priority: i64,
    pub created_at: i64,
    pub finished_at: Option<i64>,
    pub schedule_id: Option<i64>,
    pub revision: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub id: DownloadId,
    pub received: u64,
    pub total: Option<u64>,
    pub bytes_per_second: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Event {
    Changed(Box<View>),
    Removed(DownloadId),
    Progress(Vec<Progress>),
}

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Engine(#[from] EngineError),
    #[error("this download no longer exists")]
    NotFound,
    #[error("{0}")]
    Refused(udm_media::Refusal),
    #[error("this media has separate sound and video, so FFmpeg is needed to join them")]
    FfmpegMissing,
    #[error("FFmpeg could not join the sound and video: {0}")]
    Ffmpeg(String),
    /// `code` is stable and translated by the interface.
    #[error("{text}")]
    Site { code: &'static str, text: String },
    #[error("this action is not possible right now")]
    WrongState,
    #[error("{0}")]
    Invalid(String),
}
impl ServiceError {
    fn code(&self) -> &'static str {
        match self {
            Self::Engine(e) => e.code(),
            Self::Refused(r) => r.reason.code(),
            Self::Site { code, .. } => code,
            Self::FfmpegMissing => "ffmpeg_missing",
            Self::Ffmpeg(_) => "ffmpeg_failed",
            _ => "internal_error",
        }
    }
}
type Result<T> = std::result::Result<T, ServiceError>;

struct Running {
    stop: CancellationToken,
    counter: Arc<Counter>,
    /// State to use once the engine has stopped.
    after_stop: Arc<Mutex<DownloadState>>,
    done: CancellationToken,
}

#[derive(Default)]
struct Counter {
    received: AtomicU64,
    total: AtomicU64,
    total_known: AtomicBool,
    speed: Mutex<Option<(Instant, u64, f64)>>,
}

struct Inner {
    store: Mutex<Store>,
    engine: HttpEngine,
    settings: Mutex<Settings>,
    running: Mutex<HashMap<DownloadId, Running>>,
    events: broadcast::Sender<Event>,
    wake: Notify,
    shutdown: CancellationToken,
    tools: tool::Tools,
}

#[derive(Clone)]
pub struct Service(Arc<Inner>);

impl Service {
    /// Opens the saved state and starts the queue. Must run inside Tokio.
    pub fn start(mut store: Store, default_folder: &Path, tuning: Tuning) -> Result<Self> {
        if !store.destinations()?.iter().any(|d| d.is_default) {
            store.add_destination("Downloads", &default_folder.to_string_lossy(), true)?;
        }
        store.recover()?;
        let settings = store.setting::<Settings>("general")?.unwrap_or_default().cleaned();
        let limiter = Arc::new(Limiter::new(settings.speed_limit_bps));
        let service = Self(Arc::new(Inner {
            store: Mutex::new(store),
            engine: HttpEngine::new(limiter, tuning)?,
            settings: Mutex::new(settings),
            running: Mutex::default(),
            events: broadcast::channel(1024).0,
            wake: Notify::new(),
            shutdown: CancellationToken::new(),
            tools: Default::default(),
        }));
        tokio::spawn(service.clone().queue_loop());
        tokio::spawn(service.clone().progress_loop());
        Ok(service)
    }

    pub fn store(&self) -> MutexGuard<'_, Store> {
        self.0.store.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn events(&self) -> broadcast::Receiver<Event> {
        self.0.events.subscribe()
    }
    pub fn settings(&self) -> Settings {
        self.0.settings.lock().unwrap().clone()
    }
    pub fn set_settings(&self, s: Settings) -> Result<Settings> {
        let s = s.cleaned();
        self.store().set_setting("general", &s)?;
        *self.0.settings.lock().unwrap() = s.clone();
        self.0.wake.notify_one();
        Ok(s)
    }

    fn context(&self, private_ok: bool) -> PolicyContext {
        PolicyContext {
            private_address_confirmed: private_ok,
            blocked_hosts: self.settings().blocked_hosts,
            not_authorised: None,
        }
    }
    /// For new links. Also asks the website modules whether the site allows it.
    fn context_for(&self, c: &Candidate, private_ok: bool) -> PolicyContext {
        let ready = c.kind == DownloadKind::Site && self.can_save(&c.url) == Save::Ready;
        let site = udm_sites::blocks(c).filter(|_| !ready);
        let not_authorised = site.map(|s| self.not_yet(s, &c.url).unwrap_or_else(|| s.message().into()));
        PolicyContext { not_authorised, ..self.context(private_ok) }
    }
    /// Better than the site's own message if website downloads are involved.
    fn not_yet(&self, site: &dyn udm_sites::Site, link: &str) -> Option<String> {
        let name = site.name();
        match self.can_save(link) {
            Save::No | Save::OpenVideo => None,
            Save::Off => Some(format!(
                "The app can save public videos from {name} after you turn on website downloads in its settings."
            )),
            Save::Ready => Some(format!(
                "Choose what to save. {name}'s terms may forbid it, so save only videos that you may copy."
            )),
        }
    }
    /// Finds out what a link is. Whoever asks cannot choose the website kind.
    fn settle(&self, c: &mut Candidate) {
        c.url = c.url.trim().to_string();
        if matches!(c.kind, DownloadKind::File | DownloadKind::Site) {
            c.kind = kind_of(&c.url);
            if let Some((_, link)) = self.tool_link(&c.url).filter(|_| self.can_save(&c.url) == Save::Ready) {
                (c.kind, c.url) = (DownloadKind::Site, link);
            }
        }
    }

    pub fn add(&self, mut c: Candidate, o: AddOptions) -> Result<Added> {
        if let Some(key) = &o.request_key
            && let Some(id) = self.store().by_request_key(key)?
        {
            return Ok(Added::Accepted { id });
        }
        self.settle(&mut c);
        let id = DownloadId::new();
        let origin = origin(&c.url);
        let context = |c: &Candidate| {
            if o.offered_by_site {
                self.context(o.private_address_confirmed)
            } else {
                self.context_for(c, o.private_address_confirmed)
            }
        };
        // Rules run only for links that are allowed, and their result is
        // checked again like any other link.
        if c.kind == DownloadKind::File
            && policy::evaluate(&c, &context(&c)).is_allowed()
            && let Some(better) = self.apply_rules(&c.url)?
        {
            c.kind = kind_of(&better);
            c.url = better;
        }
        let pick = Pick {
            max_height: o.pick.as_ref().and_then(|p| p.max_height).or(o.max_height),
            ..o.pick.unwrap_or_default()
        };
        let verdict = match policy::approve(id, &c, &context(&c)) {
            Ok(job) => {
                if !o.allow_duplicate
                    && let Some((d, finished)) = self.duplicate_of(&c, &pick)?
                {
                    // It stopped because its link was too old. This one is new.
                    if d.url != job.url().as_str() && failed_by_link(&d) {
                        self.store().set_url(d.id, job.url().as_str(), o.private_address_confirmed)?;
                        self.resume(d.id)?;
                        return Ok(Added::Accepted { id: d.id });
                    }
                    return Ok(Added::Duplicate { id: d.id, name: d.name, finished });
                }
                let title = c.title.as_deref().and_then(names::from_title);
                let titled = title.as_ref().map(|t| {
                    let (_, ext) = job.url().path().rsplit_once('.').unwrap_or_default();
                    let known = categories::media_kind(&format!("a.{ext}")) != "other";
                    if known { format!("{t}.{}", ext.to_ascii_lowercase()) } else { t.clone() }
                });
                let guess = o.name.as_deref().or(c.suggested_name.as_deref()).map(names::safe_file_name).or(titled);
                let mut name = guess.unwrap_or_else(|| {
                    names::safe_file_name(job.url().path_segments().and_then(|mut s| s.next_back()).unwrap_or_default())
                });
                if c.kind != DownloadKind::File {
                    name = media::video_name(&name, "mp4");
                }
                let mut store = self.store();
                let rules = store.category_rules()?;
                let category = categories::find(&rules, &name, job.url().host_str().unwrap_or_default());
                let destinations = store.destinations()?;
                let destination_id = o
                    .destination_id
                    .or(category.and_then(|c| c.destination_id))
                    .filter(|id| destinations.iter().any(|d| d.id == *id))
                    .or_else(|| destinations.iter().find(|d| d.is_default).map(|d| d.id))
                    .ok_or_else(|| ServiceError::Invalid("no download folder is set".into()))?;
                store.add(&NewDownload {
                    id,
                    request_key: o.request_key,
                    kind: c.kind,
                    state: if o.start_paused { DownloadState::Paused } else { DownloadState::Queued },
                    name,
                    destination_id,
                    url: job.url().to_string(),
                    page_origin: c.page_origin.as_deref().map(crate::origin),
                    private_ok: o.private_address_confirmed,
                })?;
                if o.name.is_some() {
                    store.set_setting(&format!("name.{id}"), &true)?;
                }
                if let Some(h) = pick.max_height {
                    store.set_setting(&format!("height.{id}"), &h)?;
                }
                if pick != Pick::up_to(pick.max_height) {
                    store.set_setting(&format!("pick.{id}"), &pick)?;
                }
                if let Some(t) = title.filter(|_| o.name.is_none()) {
                    store.set_setting(&format!("title.{id}"), &t)?;
                }
                if o.schedule_id.is_some() {
                    store.set_download_schedule(id, o.schedule_id)?;
                }
                store.log_verdict(Some(id), &origin, &Verdict::allowed())?;
                drop(store);
                self.changed(id);
                self.0.wake.notify_one();
                return Ok(Added::Accepted { id });
            }
            Err(v) => v,
        };
        self.store().log_verdict(None, &origin, &verdict)?;
        Ok(Added::NotAllowed { verdict })
    }

    fn duplicate_of(&self, c: &Candidate, pick: &Pick) -> Result<Option<(Download, bool)>> {
        let key = policy::media_key(&c.url);
        let store = self.store();
        for d in store.list()? {
            if d.state == DownloadState::Cancelled || d.kind != c.kind || policy::media_key(&d.url) != key {
                continue;
            }
            let height = store.setting(&format!("height.{}", d.id))?;
            let old = store.setting::<Pick>(&format!("pick.{}", d.id))?.unwrap_or(Pick::up_to(height));
            let finished = d.state == DownloadState::Completed;
            // A file that was moved or deleted may be downloaded again.
            if old == *pick && (!finished || d.folder.join(&d.relative_path).exists()) {
                return Ok(Some((d, finished)));
            }
        }
        Ok(None)
    }

    /// Takes a newer link to the same media from the browser that added the
    /// download. A download that failed because of its old link continues.
    pub fn renew_link(&self, id: DownloadId, url: &str, asked_by: &str) -> Result<bool> {
        use DownloadState::*;
        let (d, key) = {
            let store = self.store();
            (store.get(id)?.ok_or(ServiceError::NotFound)?, store.request_key(id)?)
        };
        let own = key.is_some_and(|k| k.starts_with(asked_by));
        let same = d.url != url && policy::media_key(&d.url) == policy::media_key(url);
        if !own || !same || matches!(d.state, Completed | Cancelled) {
            return Ok(false);
        }
        let c = Candidate {
            url: url.into(),
            kind: d.kind,
            page_origin: d.page_origin.clone(),
            suggested_name: None,
            title: None,
            encrypted_media_seen: false,
        };
        let Ok(job) = policy::approve(id, &c, &self.context_for(&c, d.private_ok)) else { return Ok(false) };
        self.store().set_url(id, job.url().as_str(), d.private_ok)?;
        if failed_by_link(&d) {
            self.resume(id)?;
        }
        Ok(true)
    }

    /// Reads which qualities a stream offers. Nothing is added or saved.
    pub async fn qualities(&self, mut c: Candidate, private_confirmed: bool) -> Result<Qualities> {
        self.settle(&mut c);
        let job = match policy::approve(DownloadId::new(), &c, &self.context_for(&c, private_confirmed)) {
            Ok(job) => job,
            Err(verdict) => return Ok(Qualities::NotAllowed { verdict }),
        };
        if c.kind == DownloadKind::File {
            return Ok(Qualities::Found { heights: vec![] });
        }
        if c.kind == DownloadKind::Site {
            return match self.look_at(&job, false).await {
                Ok(v) => {
                    let mut heights: Vec<u64> = v.found.videos.iter().filter_map(|c| c.height).collect();
                    heights.dedup();
                    Ok(Qualities::Found { heights })
                }
                Err(ServiceError::Refused(r)) => Ok(Qualities::NotAllowed { verdict: options::verdict(r) }),
                Err(e) => Err(e),
            };
        }
        match tokio::time::timeout(Duration::from_secs(15), self.heights(&job)).await {
            Err(_) => Err(EngineError::Incomplete.into()),
            Ok(Ok(heights)) => Ok(Qualities::Found { heights }),
            Ok(Err(ServiceError::Refused(r))) => Ok(Qualities::NotAllowed { verdict: options::verdict(r) }),
            Ok(Err(e)) => Err(e),
        }
    }

    /// Checks that the app would get the same file as the browser. Sites that
    /// need the browser's sign-in fail here, and the browser keeps its download.
    pub async fn can_take_over(&self, c: &Candidate, expected: Option<u64>) -> bool {
        let Ok(job) = policy::approve(DownloadId::new(), c, &self.context(false)) else { return false };
        let check = tokio::time::timeout(Duration::from_secs(15), self.0.engine.check(&job)).await;
        let Ok(Ok(meta)) = check else { return false };
        match expected {
            Some(size) => meta.total == Some(size),
            None => meta.content_type.as_deref() != Some("text/html"),
        }
    }

    pub fn list(&self) -> Result<Vec<View>> {
        let store = self.store();
        store.list()?.into_iter().map(|d| view(&store, d)).collect()
    }
    pub fn get(&self, id: DownloadId) -> Result<View> {
        let store = self.store();
        let d = store.get(id)?.ok_or(ServiceError::NotFound)?;
        view(&store, d)
    }

    pub async fn pause(&self, id: DownloadId) -> Result<()> {
        self.halt(id, DownloadState::Paused).await
    }

    /// Stops a download and deletes its unfinished data. Finished files stay.
    pub async fn cancel(&self, id: DownloadId) -> Result<()> {
        self.halt(id, DownloadState::Cancelled).await?;
        self.discard(id)?;
        self.changed(id);
        Ok(())
    }

    async fn halt(&self, id: DownloadId, to: DownloadState) -> Result<()> {
        use DownloadState::*;
        let wait = self.0.running.lock().unwrap().get(&id).map(|r| {
            *r.after_stop.lock().unwrap() = to;
            r.stop.cancel();
            r.done.clone()
        });
        if let Some(done) = wait {
            done.cancelled().await;
        }
        let from: &[DownloadState] =
            if to == Paused { &[Queued, Checking] } else { &[Queued, Checking, Paused, Failed] };
        let moved = self.store().transition(id, from, to, None)?;
        let now = self.get(id)?.state;
        if moved {
            self.changed(id);
        }
        // It may have finished just before the stop arrived.
        if now == to { Ok(()) } else { Err(ServiceError::WrongState) }
    }

    /// Continues a paused download, or tries a failed one again.
    pub fn resume(&self, id: DownloadId) -> Result<()> {
        use DownloadState::*;
        if !self.store().transition(id, &[Paused, Failed, Cancelled], Queued, None)? {
            return Err(ServiceError::WrongState);
        }
        self.changed(id);
        self.0.wake.notify_one();
        Ok(())
    }

    /// A download as it is right now. The saved state is a little behind while
    /// it runs. Only for who added it, so others cannot look around.
    pub fn progress_of(&self, id: DownloadId, asked_by: &str) -> Result<View> {
        let mut v = {
            let store = self.store();
            if !store.request_key(id)?.is_some_and(|k| k.starts_with(asked_by)) {
                return Err(ServiceError::NotFound);
            }
            view(&store, store.get(id)?.ok_or(ServiceError::NotFound)?)?
        };
        if let Some(r) = self.0.running.lock().unwrap().get(&id).filter(|_| v.state == DownloadState::Running) {
            v.received = r.counter.received.load(Ordering::Relaxed);
            if r.counter.total_known.load(Ordering::Relaxed) {
                v.total = Some(r.counter.total.load(Ordering::Relaxed));
            }
        }
        Ok(v)
    }

    /// Uses a fresh link for a download whose old link expired.
    pub fn replace_link(&self, id: DownloadId, url: &str, private_confirmed: bool) -> Result<Added> {
        let d = self.store().get(id)?.ok_or(ServiceError::NotFound)?;
        if !matches!(d.state, DownloadState::Paused | DownloadState::Failed | DownloadState::Cancelled) {
            return Err(ServiceError::WrongState);
        }
        let mut c = Candidate {
            url: url.trim().into(),
            kind: d.kind,
            page_origin: None,
            suggested_name: None,
            title: None,
            encrypted_media_seen: false,
        };
        if d.kind == DownloadKind::Site {
            self.settle(&mut c);
            if c.kind != d.kind {
                return Err(ServiceError::Invalid("use the link of a video on the same kind of website".into()));
            }
        }
        match policy::approve(id, &c, &self.context_for(&c, private_confirmed)) {
            Err(verdict) => Ok(Added::NotAllowed { verdict }),
            Ok(job) => {
                self.store().set_url(id, job.url().as_str(), private_confirmed)?;
                self.resume(id)?;
                Ok(Added::Accepted { id })
            }
        }
    }

    /// Takes a download off the list. A finished file stays on disk.
    pub async fn remove(&self, id: DownloadId) -> Result<()> {
        let state = self.get(id)?.state;
        if state != DownloadState::Completed && state != DownloadState::Cancelled {
            match self.cancel(id).await {
                Ok(()) | Err(ServiceError::WrongState) => {}
                Err(e) => return Err(e),
            }
        }
        self.store().remove(id)?;
        let _ = self.0.events.send(Event::Removed(id));
        Ok(())
    }

    pub fn set_priority(&self, id: DownloadId, priority: i64) -> Result<()> {
        self.store().set_priority(id, priority.clamp(-10, 10))?;
        self.changed(id);
        self.0.wake.notify_one();
        Ok(())
    }
    pub fn set_schedule(&self, id: DownloadId, schedule: Option<i64>) -> Result<()> {
        self.store().set_download_schedule(id, schedule)?;
        self.changed(id);
        self.0.wake.notify_one();
        Ok(())
    }
    pub fn save_schedule(&self, s: &Schedule) -> Result<i64> {
        let id = self.store().save_schedule(s)?;
        self.0.wake.notify_one();
        Ok(id)
    }

    /// Finished files, with a check that each one still exists.
    pub fn library(&self, search: &str) -> Result<Vec<LibraryItem>> {
        let mut items = self.store().library(search)?;
        for i in &mut items {
            let missing = !Path::new(&i.path).exists();
            if missing != i.missing {
                i.missing = missing;
                self.store().set_missing(i.id, missing)?;
            }
        }
        Ok(items)
    }

    /// Saves running downloads, then stops. They continue at the next start.
    pub async fn shutdown(&self) {
        self.0.shutdown.cancel();
        let waits: Vec<_> = {
            let running = self.0.running.lock().unwrap();
            running
                .values()
                .map(|r| {
                    *r.after_stop.lock().unwrap() = DownloadState::Queued;
                    r.stop.cancel();
                    r.done.clone()
                })
                .collect()
        };
        for done in waits {
            done.cancelled().await;
        }
    }

    fn changed(&self, id: DownloadId) {
        if let Ok(v) = self.get(id) {
            let _ = self.0.events.send(Event::Changed(Box::new(v)));
        }
    }

    fn discard(&self, id: DownloadId) -> Result<()> {
        let store = self.store();
        if let Some(d) = store.get(id)? {
            match std::fs::remove_file(part_file(&d)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(EngineError::from(e).into()),
                _ => {}
            }
            let _ = std::fs::remove_file(media::subtitle_file(&d));
            match std::fs::remove_dir_all(media::folder(&d)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(EngineError::from(e).into()),
                _ => {}
            }
            store.clear_parts(id)?;
        }
        Ok(())
    }

    async fn queue_loop(self) {
        loop {
            if let Err(e) = self.fill() {
                eprintln!("queue error: {e}");
            }
            tokio::select! {
                _ = self.0.shutdown.cancelled() => return,
                _ = self.0.wake.notified() => {}
                // Schedules open and close with the clock.
                _ = tokio::time::sleep(Duration::from_secs(5)) => {}
            }
        }
    }

    /// Starts waiting downloads while there is room, and applies schedules.
    fn fill(&self) -> Result<()> {
        if self.0.shutdown.is_cancelled() {
            return Ok(());
        }
        let settings = self.settings();
        let now = chrono::Local::now();
        let schedules = self.store().schedules()?;
        let limit = schedule::speed_limit(&schedules, now, settings.speed_limit_bps);
        if limit != self.0.engine.limiter.get() {
            self.0.engine.limiter.set(limit);
        }
        let open = |store: &Store, id| -> Result<bool> {
            let wanted = store.download_schedule(id)?;
            Ok(wanted.is_none_or(|w| schedules.iter().any(|s| s.id == w && schedule::is_open(s, now))))
        };
        {
            let store = self.store();
            for (id, r) in self.0.running.lock().unwrap().iter() {
                if !r.stop.is_cancelled() && !open(&store, *id)? {
                    *r.after_stop.lock().unwrap() = DownloadState::Queued;
                    r.stop.cancel();
                }
            }
        }
        let queued = self.store().queued()?;
        for id in queued {
            if self.0.running.lock().unwrap().len() >= settings.max_active {
                break;
            }
            let started = {
                let mut store = self.store();
                open(&store, id)? && store.transition(id, &[DownloadState::Queued], DownloadState::Running, None)?
            };
            if started {
                self.launch(id);
            }
        }
        Ok(())
    }

    fn launch(&self, id: DownloadId) {
        let stop = CancellationToken::new();
        let counter = Arc::new(Counter::default());
        let after_stop = Arc::new(Mutex::new(DownloadState::Paused));
        let done = CancellationToken::new();
        self.0.running.lock().unwrap().insert(
            id,
            Running {
                stop: stop.clone(),
                counter: counter.clone(),
                after_stop: after_stop.clone(),
                done: done.clone(),
            },
        );
        self.changed(id);
        let me = self.clone();
        let link = move |me: &Self| me.store().get(id).ok().flatten();
        let before = link(&me).map(|d| d.url);
        tokio::spawn(async move {
            let result = me.download(id, stop, counter).await;
            let saved = {
                use DownloadState::*;
                let mut store = me.store();
                match &result {
                    Ok(()) => store.transition(id, &[Running, Processing], Completed, None),
                    Err(ServiceError::Engine(EngineError::Stopped)) => {
                        store.transition(id, &[Running], *after_stop.lock().unwrap(), None)
                    }
                    Err(e) => store.transition(id, &[Running, Processing], Failed, Some((e.code(), &e.to_string()))),
                }
            };
            if let Err(e) = saved {
                eprintln!("could not save the state of {id}: {e}");
            }
            me.0.running.lock().unwrap().remove(&id);
            done.cancel();
            // The browser may have given a newer link while the old one was used.
            if link(&me).is_some_and(|d| failed_by_link(&d) && Some(&d.url) != before.as_ref()) {
                let _ = me.resume(id);
            }
            me.changed(id);
            me.0.wake.notify_one();
        });
    }

    async fn download(&self, id: DownloadId, stop: CancellationToken, counter: Arc<Counter>) -> Result<()> {
        let (d, parts) = {
            let store = self.store();
            (store.get(id)?.ok_or(ServiceError::NotFound)?, store.parts(id)?)
        };
        // Settings may have changed since it was added, so check again.
        let c = Candidate {
            url: d.url.clone(),
            kind: d.kind,
            page_origin: d.page_origin.clone(),
            suggested_name: None,
            title: None,
            encrypted_media_seen: false,
        };
        // The website was asked when the download was added.
        let job = policy::approve(id, &c, &self.context(d.private_ok)).map_err(|v| ServiceError::Invalid(v.message))?;
        tokio::fs::create_dir_all(&d.folder).await.map_err(EngineError::from)?;
        if d.kind == DownloadKind::Site {
            return self.download_site(d, job, stop, counter).await;
        }
        if d.kind != DownloadKind::File {
            return self.download_media(d, job, stop, counter).await;
        }
        counter.received.store(d.durable, Ordering::Relaxed);
        if let Some(t) = d.total {
            counter.total.store(t, Ordering::Relaxed);
            counter.total_known.store(true, Ordering::Relaxed);
        }
        let saved = match (&d.validator, d.total) {
            (Some(v), Some(total)) if !parts.is_empty() => Some(Saved { validator: v.clone(), total, parts }),
            _ => None,
        };
        let part_file = part_file(&d);
        let request =
            Request { job, part_file: part_file.clone(), saved, connections: self.settings().connections, stop };
        let observer = Arc::new(Recorder { service: self.clone(), id, counter });
        self.0.engine.run(request, observer).await?;
        self.finish(id, part_file).await
    }

    async fn finish(&self, id: DownloadId, part_file: PathBuf) -> Result<()> {
        let d = {
            let mut store = self.store();
            store.transition(id, &[DownloadState::Running], DownloadState::Processing, None)?;
            store.get(id)?.ok_or(ServiceError::NotFound)?
        };
        let me = self.clone();
        tokio::task::spawn_blocking(move || me.complete(&d, &part_file))
            .await
            .map_err(|e| ServiceError::Invalid(e.to_string()))?
    }

    fn complete(&self, d: &Download, part_file: &Path) -> Result<()> {
        let path = udm_engine::finish(part_file, &d.folder, &d.relative_path)?;
        let subtitle = media::subtitle_file(d);
        if subtitle.exists() {
            let name = path.with_extension("vtt").file_name().unwrap_or_default().to_string_lossy().into_owned();
            udm_engine::finish(&subtitle, &d.folder, &name)?;
        }
        let size = std::fs::metadata(&path).map_err(EngineError::from)?.len();
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let store = self.store();
        store.set_name(d.id, &name)?;
        let host = url::Url::parse(&d.url).ok().and_then(|u| u.host_str().map(String::from)).unwrap_or_default();
        let rules = store.category_rules()?;
        let category = categories::find(&rules, &name, &host).map(|c| c.category.as_str());
        store.add_library_item(d.id, &path.to_string_lossy(), size, categories::media_kind(&name), category)?;
        store.clear_parts(d.id)?;
        Ok(())
    }

    async fn progress_loop(self) {
        let mut tick = tokio::time::interval(Duration::from_millis(500));
        loop {
            tokio::select! {
                _ = self.0.shutdown.cancelled() => return,
                _ = tick.tick() => {}
            }
            let list: Vec<Progress> =
                self.0.running.lock().unwrap().iter().map(|(id, r)| r.counter.progress(*id)).collect();
            if !list.is_empty() {
                let _ = self.0.events.send(Event::Progress(list));
            }
        }
    }
}

impl Counter {
    fn progress(&self, id: DownloadId) -> Progress {
        let received = self.received.load(Ordering::Relaxed);
        let now = Instant::now();
        let mut last = self.speed.lock().unwrap();
        let speed = match *last {
            Some((at, before, speed)) => {
                let secs = now.duration_since(at).as_secs_f64().max(0.001);
                let current = received.saturating_sub(before) as f64 / secs;
                speed * 0.7 + current * 0.3
            }
            None => 0.0,
        };
        *last = Some((now, received, speed));
        Progress {
            id,
            received,
            total: self.total_known.load(Ordering::Relaxed).then(|| self.total.load(Ordering::Relaxed)),
            bytes_per_second: speed as u64,
        }
    }
}

/// Saves the engine's progress in the database.
struct Recorder {
    service: Service,
    id: DownloadId,
    counter: Arc<Counter>,
}
impl Observer for Recorder {
    fn planned(&self, m: &Meta, parts: &[Part]) -> std::result::Result<(), String> {
        self.counter.received.store(0, Ordering::Relaxed);
        self.counter.total.store(m.total.unwrap_or(0), Ordering::Relaxed);
        self.counter.total_known.store(m.total.is_some(), Ordering::Relaxed);
        {
            let mut store = self.service.store();
            let chosen: Option<bool> = store.setting(&format!("name.{}", self.id)).map_err(|e| e.to_string())?;
            if chosen.is_none() {
                let title: Option<String> = store.setting(&format!("title.{}", self.id)).map_err(|e| e.to_string())?;
                // Only media takes the page's title. A document keeps its own name.
                let name = match (title, options::media_ending(m)) {
                    (Some(t), Some(ext)) => format!("{t}.{ext}"),
                    _ => m.file_name.clone(),
                };
                store.set_name(self.id, &name).map_err(|e| e.to_string())?;
            }
            store.save_plan(self.id, m.total, m.ranges, m.validator.as_ref(), parts).map_err(|e| e.to_string())?;
        }
        self.service.changed(self.id);
        Ok(())
    }
    fn durable(&self, part: u32, durable: u64) -> std::result::Result<(), String> {
        self.service.store().save_durable(self.id, part, durable).map_err(|e| e.to_string())
    }
    fn received(&self, bytes: usize) {
        self.counter.received.fetch_add(bytes as u64, Ordering::Relaxed);
    }
}

fn view(store: &Store, d: Download) -> Result<View> {
    let received = if d.state == DownloadState::Completed { d.total.unwrap_or(d.durable) } else { d.durable };
    Ok(View {
        schedule_id: store.download_schedule(d.id)?,
        site: url::Url::parse(&d.url).ok().and_then(|u| u.host_str().map(String::from)).unwrap_or_default(),
        path: d.folder.join(&d.relative_path).to_string_lossy().into_owned(),
        folder: d.folder.to_string_lossy().into_owned(),
        id: d.id,
        name: d.name,
        kind: d.kind,
        state: d.state,
        total: d.total,
        received,
        error_code: d.error_code,
        error_detail: d.error_detail,
        priority: d.priority,
        created_at: d.created_at,
        finished_at: d.finished_at,
        revision: d.revision,
    })
}

/// These answers usually mean that a link is too old.
fn failed_by_link(d: &Download) -> bool {
    let codes = ["forbidden", "expired_link", "login_or_paywall"];
    d.state == DownloadState::Failed && d.error_code.as_ref().is_some_and(|e| codes.contains(&e.as_str()))
}

fn part_file(d: &Download) -> PathBuf {
    d.folder.join(format!(".{}.udmpart", d.id))
}

/// Scheme, host and port only. Paths and queries can hold private details.
pub fn origin(url: &str) -> String {
    url::Url::parse(url).map_or_else(|_| "invalid".into(), |u| u.origin().ascii_serialization())
}

fn kind_of(url: &str) -> DownloadKind {
    let path = url::Url::parse(url).map(|u| u.path().to_ascii_lowercase()).unwrap_or_default();
    if path.ends_with(".m3u8") {
        DownloadKind::Hls
    } else if path.ends_with(".mpd") {
        DownloadKind::Dash
    } else {
        DownloadKind::File
    }
}

/// Current time for callers that show relative dates.
pub fn now() -> i64 {
    now_ms()
}
