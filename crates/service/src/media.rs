//! Downloads finished, unencrypted HLS and DASH media.

use crate::{Counter, Result, Service, ServiceError, categories, origin, part_file};
use futures_util::{StreamExt, stream};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};
use tokio_util::sync::CancellationToken;
use udm_core::{
    DownloadKind, Part,
    policy::{ApprovedJob, Verdict},
};
use udm_engine::EngineError;
use udm_media::{Container, Pick, Plan, Refusal, Segment, Track, boxes, dash, hls, vtt};
use udm_store::Download;

pub(crate) const MAX_PLAYLIST: usize = 20 << 20;
/// How much of one segment is checked for encryption marks.
const CHECK_BYTES: u64 = 16 << 20;

/// Finished segments wait here, so a pause loses at most the open ones.
pub(crate) fn folder(d: &Download) -> PathBuf {
    d.folder.join(format!(".{}.segments", d.id))
}

pub(crate) fn video_name(name: &str, ext: &str) -> String {
    let stem = match name.rsplit_once('.') {
        Some((stem, e)) if e.eq_ignore_ascii_case("m3u8") || e.eq_ignore_ascii_case("mpd") => stem,
        Some((stem, _)) if categories::media_kind(name) != "other" => stem,
        _ => name,
    };
    let common = ["master", "index", "playlist", "manifest", "media", "download", "stream", "main"];
    let stem = if stem.is_empty() || common.contains(&stem.to_ascii_lowercase().as_str()) { "video" } else { stem };
    format!("{stem}.{ext}")
}

impl From<Refusal> for ServiceError {
    fn from(r: Refusal) -> Self {
        Self::Refused(r)
    }
}

impl Service {
    pub(crate) async fn download_media(
        &self,
        d: Download,
        job: ApprovedJob,
        stop: CancellationToken,
        counter: Arc<Counter>,
    ) -> Result<()> {
        let result = self.media(&d, &job, &stop, &counter).await;
        match &result {
            Ok(_) => {}
            Err(ServiceError::Refused(r)) => {
                let v = r.protection.map_or_else(|| Verdict::refused(r.reason), Verdict::drm);
                self.store().log_verdict(Some(d.id), &origin(&d.url), &v)?;
                // Nothing of a refused stream stays on disk.
                self.discard(d.id)?;
            }
            Err(_) => {
                // Segments that were still open are gone, so only files count.
                let durable = saved(&folder(&d)).unwrap_or(0);
                let part = Part { index: 0, start: 0, end: None, durable };
                self.store().save_plan(d.id, None, false, None, &[part])?;
            }
        }
        let file = result?;
        let size = fs::metadata(&file).map_err(EngineError::from)?.len();
        self.store().save_plan(d.id, Some(size), false, None, &[])?;
        self.finish(d.id, file).await
    }

    async fn media(
        &self,
        d: &Download,
        job: &ApprovedJob,
        stop: &CancellationToken,
        counter: &Counter,
    ) -> Result<PathBuf> {
        let pick = self.pick(job)?;
        let plan = self.plan(job, &pick, stop).await?;
        let alone = pick.sound_only() && plan.audio.is_none();
        // Sound in a transport stream is put into an ordinary sound file.
        let convert = alone && plan.main.container == Container::Ts;
        let ffmpeg = match plan.audio.is_some() || convert {
            true => Some(find_ffmpeg().ok_or(ServiceError::FfmpegMissing)?),
            // WebM from pieces plays, but does not say how long it is. FFmpeg
            // adds that if it is there.
            false if plan.main.container == Container::WebM && plan.main.segments.len() > 1 => find_ffmpeg(),
            false => None,
        };
        let ext = match &plan.audio {
            None if alone && matches!(plan.main.container, Container::Mp4 | Container::Ts) => "m4a",
            None => extension(&plan.main),
            Some(a) => joined_format(plan.main.container, a.container),
        };
        self.store().set_name(d.id, &video_name(&d.name, ext))?;
        self.changed(d.id);

        let dir = folder(d);
        prepare(&dir, &plan).map_err(EngineError::from)?;
        let tracks: Vec<(&str, &Track)> = [("v", Some(&plan.main)), ("a", plan.audio.as_ref())]
            .into_iter()
            .filter_map(|(n, t)| Some((n, t?)))
            .collect();
        counter.received.store(saved(&dir).map_err(EngineError::from)?, Ordering::Relaxed);

        // The first file of each track shows whether the media is protected.
        // It is checked before anything else is fetched.
        for (name, t) in &tracks {
            let all = files(&dir, name, t);
            let (path, segment) = &all[0];
            self.segment(job, segment, path, stop, counter).await?;
            check(path, t.container)?;
        }
        if let Some(t) = &plan.subtitle {
            self.subtitle(d, job, t, stop).await?;
        }
        let work: Vec<_> = tracks
            .iter()
            .flat_map(|(name, t)| files(&dir, name, t).into_iter().skip(1).map(|(p, s)| (p, s, t.container)))
            .collect();
        let count = work.len() + tracks.len();
        // One failure stops the other segments too.
        let all = stop.child_token();
        let (done, done_bytes) = (AtomicUsize::new(0), AtomicU64::new(0));
        let jobs: Vec<_> = work
            .iter()
            .map(|(path, segment, container)| {
                let (done, done_bytes, all) = (&done, &done_bytes, &all);
                async move {
                    self.segment(job, segment, path, all, counter).await?;
                    check(path, *container)?;
                    let size = fs::metadata(path).map_err(EngineError::from)?.len();
                    let bytes = done_bytes.fetch_add(size, Ordering::Relaxed) + size;
                    let n = done.fetch_add(1, Ordering::Relaxed) as u64 + 1;
                    // Streams do not state their size, so this is an estimate.
                    let guess = bytes / n * count as u64;
                    counter.total.store(guess.max(counter.received.load(Ordering::Relaxed)), Ordering::Relaxed);
                    counter.total_known.store(true, Ordering::Relaxed);
                    Ok::<_, ServiceError>(())
                }
            })
            .collect();
        // Waits for every open segment, even after a failure. Otherwise a file
        // could still be moving into place while the result is saved.
        let mut running = stream::iter(jobs).buffer_unordered(self.settings().connections);
        let mut failure = None;
        while let Some(r) = running.next().await {
            if let Err(e) = r {
                all.cancel();
                failure.get_or_insert(e);
            }
        }
        drop(running);
        if let Some(e) = failure {
            return Err(e);
        }

        let out = part_file(d);
        let mut joined = vec![];
        for (name, t) in &tracks {
            let to = if ffmpeg.is_some() { dir.join(format!("{name}.joined")) } else { out.clone() };
            let from: Vec<_> = files(&dir, name, t).into_iter().map(|f| f.0).collect();
            let target = to.clone();
            tokio::task::spawn_blocking(move || join(&from, &target))
                .await
                .map_err(|e| ServiceError::Invalid(e.to_string()))?
                .map_err(EngineError::from)?;
            joined.push(to);
        }
        if let Some(ffmpeg) = ffmpeg {
            merge(&ffmpeg, &joined, &out, ext, stop).await?;
        }
        tokio::fs::remove_dir_all(&dir).await.map_err(EngineError::from)?;
        Ok(out)
    }

    /// Saves the subtitles beside the video's unfinished file.
    async fn subtitle(&self, d: &Download, job: &ApprovedJob, t: &Track, stop: &CancellationToken) -> Result<()> {
        let to = subtitle_file(d);
        if to.exists() {
            return Ok(());
        }
        let all = t.segments.iter().map(|s| async move {
            let (_, text) = self.0.engine.fetch_small(job, &s.url, MAX_PLAYLIST, stop).await?;
            Ok::<_, ServiceError>(String::from_utf8_lossy(&text).into_owned())
        });
        let mut all = stream::iter(all.collect::<Vec<_>>()).buffered(4);
        let mut pieces = vec![];
        while let Some(p) = all.next().await {
            pieces.push(p?);
        }
        let text =
            vtt::join(&pieces).ok_or_else(|| ServiceError::Invalid("the subtitles have an unknown format".into()))?;
        let temp = to.with_extension("new");
        tokio::fs::write(&temp, text).await.map_err(EngineError::from)?;
        Ok(tokio::fs::rename(&temp, &to).await.map_err(EngineError::from)?)
    }

    async fn segment(
        &self,
        job: &ApprovedJob,
        s: &Segment,
        to: &Path,
        stop: &CancellationToken,
        counter: &Counter,
    ) -> Result<()> {
        if to.exists() {
            return Ok(());
        }
        let count = |n: i64| {
            counter.received.fetch_add(n as u64, Ordering::Relaxed); // wraps correctly for negative numbers
        };
        Ok(self.0.engine.fetch_segment(job, &s.url, s.range, to, stop, &count).await?)
    }

    pub(crate) async fn heights(&self, job: &ApprovedJob) -> Result<Vec<u64>> {
        let (base, text) = self.0.engine.peek(job, job.url(), MAX_PLAYLIST).await?;
        Ok(match job.kind() {
            DownloadKind::Dash => dash::heights(&text, &base)?,
            _ => hls::heights(&text, &base)?,
        })
    }

    pub(crate) fn pick(&self, job: &ApprovedJob) -> Result<Pick> {
        let store = self.store();
        let mut pick: Pick = store.setting(&format!("pick.{}", job.id()))?.unwrap_or_default();
        pick.max_height = pick.max_height.or(store.setting(&format!("height.{}", job.id()))?);
        drop(store);
        pick.max_height = pick.max_height.or(self.settings().max_height);
        Ok(pick)
    }

    async fn plan(&self, job: &ApprovedJob, pick: &Pick, stop: &CancellationToken) -> Result<Plan> {
        let (base, text) = self.0.engine.fetch_small(job, job.url(), MAX_PLAYLIST, stop).await?;
        if job.kind() == DownloadKind::Dash {
            return Ok(dash::read(&text, &base, pick)?);
        }
        match hls::read(&text, &base, pick)? {
            hls::Hls::Media(main) => Ok(Plan { main, audio: None, subtitle: None }),
            hls::Hls::Choice { main, audio, subtitle } => {
                let main = self.playlist(job, &main, stop).await?;
                let mut more = [None, None];
                for (to, url) in more.iter_mut().zip([audio, subtitle]) {
                    if let Some(url) = url {
                        *to = Some(self.playlist(job, &url, stop).await?);
                    }
                }
                let [audio, subtitle] = more;
                Ok(Plan { main, audio, subtitle })
            }
        }
    }

    async fn playlist(&self, job: &ApprovedJob, url: &url::Url, stop: &CancellationToken) -> Result<Track> {
        let (base, text) = self.0.engine.fetch_small(job, url, MAX_PLAYLIST, stop).await?;
        match hls::read(&text, &base, &Pick::default())? {
            hls::Hls::Media(t) => Ok(t),
            hls::Hls::Choice { .. } => {
                Err(Refusal { reason: udm_core::policy::Reason::UnrecognisedManifest, protection: None }.into())
            }
        }
    }
}

/// The size of all finished segments.
fn saved(dir: &Path) -> io::Result<u64> {
    let all = fs::read_dir(dir)?.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "seg"));
    Ok(all.filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum())
}

fn files(dir: &Path, name: &str, t: &Track) -> Vec<(PathBuf, Segment)> {
    t.init.iter().chain(&t.segments).enumerate().map(|(i, s)| (dir.join(format!("{name}{i}.seg")), s.clone())).collect()
}

/// Saved segments count only if the playlist still describes the same media.
/// Queries are left out because they often hold short-lived tokens.
fn prepare(dir: &Path, plan: &Plan) -> io::Result<()> {
    let mut key = String::new();
    for t in [Some(&plan.main), plan.audio.as_ref()].into_iter().flatten() {
        for s in t.init.iter().chain(&t.segments) {
            key += &format!("{}{} {:?}\n", s.url.host_str().unwrap_or_default(), s.url.path(), s.range);
        }
        key += "--\n";
    }
    let note = dir.join("plan");
    if fs::read_to_string(&note).is_ok_and(|old| old == key) {
        return Ok(());
    }
    if dir.exists() {
        fs::remove_dir_all(dir)?;
    }
    fs::create_dir_all(dir)?;
    fs::write(note, key)
}

fn check(path: &Path, container: Container) -> Result<()> {
    let mut data = Vec::new();
    fs::File::open(path).and_then(|f| f.take(CHECK_BYTES).read_to_end(&mut data)).map_err(EngineError::from)?;
    match container {
        Container::Mp4 => boxes::check_mp4(&data)?,
        Container::Ts => boxes::check_ts(&data)?,
        Container::WebM => boxes::check_webm(&data)?,
        Container::Audio => {}
    }
    Ok(())
}

fn join(from: &[PathBuf], to: &Path) -> io::Result<()> {
    let mut out = io::BufWriter::with_capacity(1 << 20, fs::File::create(to)?);
    for f in from {
        io::copy(&mut fs::File::open(f)?, &mut out)?;
    }
    out.flush()?;
    out.get_ref().sync_all()
}

/// The ending of a file with separate sound and video joined. FFmpeg writes a
/// new file, and WebM holds only WebM tracks.
pub(crate) fn joined_format(video: Container, sound: Container) -> &'static str {
    if (video, sound) == (Container::WebM, Container::WebM) { "webm" } else { "mp4" }
}
pub(crate) fn container_format(c: Container) -> &'static str {
    match c {
        Container::Mp4 => "mp4",
        Container::Ts => "ts",
        Container::WebM => "webm",
        Container::Audio => "aac",
    }
}
/// Subtitles wait here until the video is complete.
pub(crate) fn subtitle_file(d: &Download) -> PathBuf {
    d.folder.join(format!(".{}.vtt", d.id))
}

pub(crate) fn extension(t: &Track) -> &'static str {
    match t.container {
        Container::Audio => {
            let path = t.segments[0].url.path().to_ascii_lowercase();
            if path.ends_with(".mp3") {
                "mp3"
            } else if path.ends_with(".ac3") {
                "ac3"
            } else {
                "aac"
            }
        }
        c => container_format(c),
    }
}

pub(crate) fn find_ffmpeg() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("UDM_FFMPEG") {
        return Some(PathBuf::from(p)).filter(|p| p.is_file());
    }
    let name = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    // Apps started from the desktop often have a short PATH.
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .chain(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from))
        // Windows' own package manager puts programs here.
        .chain(std::env::var_os("LOCALAPPDATA").map(|d| Path::new(&d).join("Microsoft/WinGet/Links")))
        .filter(|p| p.is_absolute())
        .map(|p| p.join(name))
        .find(|p| p.is_file())
}

/// Copies the tracks into one file without changing their quality. FFmpeg can
/// read only local files here, so it never opens a network connection.
async fn merge(ffmpeg: &Path, tracks: &[PathBuf], out: &Path, ext: &str, stop: &CancellationToken) -> Result<()> {
    let local = |p: &Path| format!("file:{}", p.display());
    let mut c = tokio::process::Command::new(ffmpeg);
    c.args(["-nostdin", "-v", "error", "-y"]);
    for input in tracks {
        c.args(["-protocol_whitelist", "file", "-i"]).arg(local(input));
    }
    let format = match ext {
        "webm" => "webm",
        _ => "mp4",
    };
    if tracks.len() > 1 {
        c.args(["-map", "0:v:0", "-map", "1:a:0"]);
    } else {
        c.args(["-map", if ext == "m4a" { "0:a:0" } else { "0" }]);
    }
    c.args(["-c", "copy", "-f", format]).arg(local(out));
    c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no black window appears
    let run = c.output();
    let result = tokio::select! {
        _ = stop.cancelled() => return Err(EngineError::Stopped.into()),
        r = run => r.map_err(|e| ServiceError::Ffmpeg(e.to_string()))?,
    };
    if !result.status.success() {
        let text = String::from_utf8_lossy(&result.stderr);
        return Err(ServiceError::Ffmpeg(text.lines().last().unwrap_or("unknown error").chars().take(200).collect()));
    }
    Ok(())
}
