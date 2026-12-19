//! Saves public videos from websites through yt-dlp, a separate program that
//! the user turns on. The app never gives it cookies or an account, and it
//! refuses DRM, live, paid and private videos.

mod install;
mod menu;
mod run;

use crate::{Counter, Result, Service, ServiceError, media, origin, part_file};
use menu::Video;
use run::Program;
use serde::Serialize;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    sync::Semaphore,
};
use tokio_util::sync::CancellationToken;
use udm_core::{
    Part, names,
    policy::{ApprovedJob, Verdict},
};
use udm_engine::EngineError;
use udm_store::Download;
use url::Url;

const SETTING: &str = "website_downloads";
/// Websites answer slowly sometimes, and the program itself needs a moment.
const WAIT: Duration = Duration::from_secs(60);
/// Media links work for hours, so a choice made soon after needs no new look.
const FRESH: Duration = Duration::from_secs(10 * 60);

pub(crate) struct Tools {
    folder: OnceLock<PathBuf>,
    on: AtomicBool,
    installing: tokio::sync::Mutex<()>,
    /// Each look starts a program, so only a few may run at once.
    looks: Semaphore,
    known: Mutex<HashMap<String, (Instant, Arc<Video>)>>,
}
impl Default for Tools {
    fn default() -> Self {
        Self {
            folder: OnceLock::new(),
            on: AtomicBool::new(false),
            installing: Default::default(),
            looks: Semaphore::new(2),
            known: Mutex::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolsState {
    /// False if there is no yt-dlp for this computer.
    pub available: bool,
    pub on: bool,
    pub installing: bool,
    pub version: Option<String>,
    pub ffmpeg: bool,
    /// Names of the websites, and the hosts whose links work.
    pub sites: Vec<&'static str>,
    pub hosts: Vec<&'static str>,
}

/// Whether website downloads work, for who may know nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Websites {
    /// There is no yt-dlp for this computer.
    None,
    Off,
    Ready,
}

/// What the app can do with a link of a known website.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Save {
    No,
    /// It would work after the user turns on website downloads.
    Off,
    Ready,
    /// The website works, but this page is not one video.
    OpenVideo,
}

pub(crate) fn failed(code: &'static str, text: impl Into<String>) -> ServiceError {
    ServiceError::Site { code, text: text.into() }
}

impl Service {
    /// Says where the programs are kept. Without this, the feature is missing.
    pub fn use_tools(&self, folder: &Path) -> Result<()> {
        let on = self.store().setting(SETTING)?.unwrap_or(false);
        let _ = self.0.tools.folder.set(folder.into());
        // Left over if the computer was turned off during a download.
        let _ = std::fs::remove_dir_all(folder.join("tmp"));
        self.0.tools.on.store(on, Ordering::Relaxed);
        Ok(())
    }
    fn tools_folder(&self) -> Option<&Path> {
        self.0.tools.folder.get().map(PathBuf::as_path)
    }
    fn program(&self) -> Option<Program> {
        let p = Program::in_folder(self.tools_folder()?);
        (self.0.tools.on.load(Ordering::Relaxed) && p.is_complete()).then_some(p)
    }

    pub fn websites(&self) -> Websites {
        if self.program().is_some() {
            Websites::Ready
        } else if self.tools_folder().is_some() && install::available() {
            Websites::Off
        } else {
            Websites::None
        }
    }
    pub fn tools(&self) -> ToolsState {
        let sites = || udm_sites::all().iter().filter(|s| s.tool());
        ToolsState {
            available: self.tools_folder().is_some() && install::available(),
            on: self.program().is_some(),
            installing: self.0.tools.installing.try_lock().is_err(),
            version: self.tools_folder().and_then(install::version),
            ffmpeg: media::find_ffmpeg().is_some(),
            sites: sites().map(|s| s.name()).collect(),
            hosts: sites().flat_map(|s| s.hosts()).copied().collect(),
        }
    }
    /// The first time, this fetches the programs. Call it only after the user
    /// agreed to that.
    pub async fn turn_tools(&self, on: bool) -> Result<ToolsState> {
        let folder = self.tools_folder().ok_or(ServiceError::WrongState)?;
        if on && !Program::in_folder(folder).is_complete() {
            self.install(folder).await?;
        }
        self.store().set_setting(SETTING, &on)?;
        self.0.tools.on.store(on, Ordering::Relaxed);
        Ok(self.tools())
    }
    /// Websites change often, and only a new version follows them.
    pub async fn update_tools(&self) -> Result<ToolsState> {
        self.install(self.tools_folder().ok_or(ServiceError::WrongState)?).await?;
        self.0.tools.known.lock().unwrap().clear();
        Ok(self.tools())
    }
    async fn install(&self, folder: &Path) -> Result<()> {
        let Ok(_one) = self.0.tools.installing.try_lock() else { return Err(ServiceError::WrongState) };
        install::run(self, folder).await
    }

    /// The plain link of a video that yt-dlp may save, if it is one.
    pub(crate) fn tool_link(&self, link: &str) -> Option<(&'static dyn udm_sites::Site, String)> {
        let url = Url::parse(link.trim()).ok().filter(|u| matches!(u.scheme(), "http" | "https"))?;
        let site = udm_sites::of_page(&url).filter(|s| s.tool())?;
        Some((site, site.video(&url)?))
    }
    pub(crate) fn can_save(&self, link: &str) -> Save {
        match self.tool_link(link) {
            None => Save::No,
            Some(_) if self.program().is_some() => Save::Ready,
            Some(_) if self.tools().available => Save::Off,
            Some(_) => Save::No,
        }
    }

    /// Reads what a video offers. Nothing is saved.
    pub(crate) async fn look_at(&self, job: &ApprovedJob, again: bool) -> Result<Arc<Video>> {
        let link = job.url().as_str();
        if !again {
            let known = self.0.tools.known.lock().unwrap();
            if let Some((at, v)) = known.get(link)
                && at.elapsed() < FRESH
            {
                return Ok(v.clone());
            }
        }
        let work = async {
            let _place = self.0.tools.looks.acquire().await.map_err(|_| ServiceError::WrongState)?;
            let program = self.program().ok_or_else(off)?;
            program.read(link).await
        };
        let json = tokio::time::timeout(WAIT, work).await.map_err(|_| EngineError::Incomplete)??;
        let video = Arc::new(Video::read(json, media::find_ffmpeg().is_some())?);
        let mut known = self.0.tools.known.lock().unwrap();
        known.retain(|_, (at, _)| at.elapsed() < FRESH);
        if known.len() >= 10 {
            known.clear();
        }
        known.insert(link.into(), (Instant::now(), video.clone()));
        Ok(video)
    }

    pub(crate) async fn download_site(
        &self,
        d: Download,
        job: ApprovedJob,
        stop: CancellationToken,
        counter: Arc<Counter>,
    ) -> Result<()> {
        let result = self.site_file(&d, &job, &stop, &counter).await;
        if let Err(e) = &result {
            // The links may be the reason, so the next try reads them again.
            self.0.tools.known.lock().unwrap().remove(job.url().as_str());
            if let ServiceError::Refused(r) = e {
                let v = r.protection.map_or_else(|| Verdict::refused(r.reason), Verdict::drm);
                self.store().log_verdict(Some(d.id), &origin(&d.url), &v)?;
                self.discard(d.id)?;
            } else {
                let durable = saved(&media::folder(&d));
                let part = Part { index: 0, start: 0, end: None, durable };
                let known = counter.total_known.load(Ordering::Relaxed);
                let total = known.then(|| counter.total.load(Ordering::Relaxed)).or(d.total);
                self.store().save_plan(d.id, total, false, None, &[part])?;
            }
        }
        let file = result?;
        let size = std::fs::metadata(&file).map_err(EngineError::from)?.len();
        self.store().save_plan(d.id, Some(size), false, None, &[])?;
        self.finish(d.id, file).await
    }

    async fn site_file(
        &self,
        d: &Download,
        job: &ApprovedJob,
        stop: &CancellationToken,
        counter: &Counter,
    ) -> Result<PathBuf> {
        let program = self.program().ok_or_else(off)?;
        let dir = media::folder(d);
        let video = tokio::select! {
            _ = stop.cancelled() => return Err(EngineError::Stopped.into()),
            v = self.look_at(job, dir.exists()) => v?,
        };
        let plan = video.plan(&self.pick(job)?)?;
        prepare(&dir, &plan.format).map_err(EngineError::from)?;
        counter.received.store(saved(&dir), Ordering::Relaxed);
        counter.total.store(plan.size.unwrap_or(0), Ordering::Relaxed);
        counter.total_known.store(plan.size.is_some(), Ordering::Relaxed);
        {
            let mut store = self.store();
            let chosen: Option<bool> = store.setting(&format!("name.{}", d.id))?;
            let title = video.title.as_deref().filter(|_| chosen.is_none()).and_then(names::from_title);
            // A title can end like a file, such as "How to open a.mp4".
            let name = match title {
                Some(t) => format!("{t}.{}", plan.ending),
                None => media::video_name(&d.name, plan.ending),
            };
            store.set_name(d.id, &name)?;
            let part = Part { index: 0, start: 0, end: None, durable: saved(&dir) };
            store.save_plan(d.id, plan.size, false, None, &[part])?;
        }
        self.changed(d.id);
        tokio::fs::write(dir.join("info.json"), &video.json).await.map_err(EngineError::from)?;

        let mut c = program.command();
        c.current_dir(&dir).args(["--load-info-json", "info.json", "--output", "media.%(ext)s"]);
        c.arg(format!("--format={}", plan.format));
        if plan.joined {
            c.args(["--merge-output-format", plan.ending]);
        }
        if let Some(f) = media::find_ffmpeg() {
            c.arg("--ffmpeg-location").arg(f);
        }
        if let Some(s) = &plan.subtitle {
            c.args(["--write-subs", "--sub-format", "vtt"]).arg(format!("--sub-langs={s}"));
        }
        let limit = self.0.engine.limiter.get();
        if limit > 0 {
            c.arg("--limit-rate").arg(limit.to_string());
        }
        c.arg("--concurrent-fragments").arg(self.settings().connections.to_string());
        c.args(["--newline", "--progress", "--progress-delta", "0.4", "--progress-template"]);
        c.arg("download:UDM\t%(progress.downloaded_bytes)s\t%(progress.total_bytes)s\t%(progress.filename)s");

        let mut running = run::start(c)?;
        let mut lines = BufReader::new(running.output()).lines();
        let errors = running.errors();
        let follow = async {
            // Sound and video arrive one after another.
            let mut files: HashMap<String, u64> = HashMap::new();
            while let Ok(Some(line)) = lines.next_line().await {
                let Some((got, all, file)) = run::progress(&line) else { continue };
                files.insert(file.into(), got);
                let sum = files.values().sum();
                counter.received.store(sum, Ordering::Relaxed);
                if let Some(t) = plan.size.or(all.filter(|_| !plan.joined)) {
                    counter.total.store(t.max(sum), Ordering::Relaxed);
                    counter.total_known.store(true, Ordering::Relaxed);
                }
            }
            running.wait().await
        };
        let ended = tokio::select! {
            _ = stop.cancelled() => None,
            r = follow => Some(r),
        };
        let Some(ended) = ended else {
            running.stop().await;
            return Err(EngineError::Stopped.into());
        };
        if !ended? {
            return Err(run::explain(&errors.await.unwrap_or_default()));
        }

        let file = dir.join(format!("media.{}", plan.ending));
        if !file.is_file() {
            return Err(failed("site_failed", "yt-dlp finished without a file"));
        }
        let out = part_file(d);
        let subtitle = plan.subtitle.as_ref().map(|s| dir.join(format!("media.{s}.vtt"))).filter(|s| s.is_file());
        if let Some(s) = subtitle {
            std::fs::rename(s, media::subtitle_file(d)).map_err(EngineError::from)?;
        }
        std::fs::File::open(&file).and_then(|f| f.sync_all()).map_err(EngineError::from)?;
        std::fs::rename(file, &out).map_err(EngineError::from)?;
        std::fs::remove_dir_all(&dir).map_err(EngineError::from)?;
        Ok(out)
    }
}

pub(crate) fn off() -> ServiceError {
    failed("site_tool_off", "website downloads are turned off in the app's settings")
}

/// The size of everything that was fetched so far.
fn saved(dir: &Path) -> u64 {
    let Ok(all) = std::fs::read_dir(dir) else { return 0 };
    let media = all.flatten().filter(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        name.starts_with("media.") && !name.ends_with(".ytdl") && !name.ends_with(".vtt")
    });
    media.filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
}

/// Unfinished files are used again only for the same format.
fn prepare(dir: &Path, format: &str) -> std::io::Result<()> {
    let note = dir.join("plan");
    if std::fs::read_to_string(&note).is_ok_and(|old| old == format) {
        return Ok(());
    }
    if dir.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    std::fs::create_dir_all(dir)?;
    std::fs::write(note, format)
}
