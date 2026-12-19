//! Starts yt-dlp, and stops it together with every program it started.

use super::failed;
use crate::{Result, ServiceError};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::AsyncReadExt,
    process::{Child, ChildStdout, Command},
    task::JoinHandle,
};
use udm_core::policy::{Protection, Reason};
use udm_engine::EngineError;
use udm_media::Refusal;

const EXE: &str = if cfg!(windows) { ".exe" } else { "" };
const MOST_OUTPUT: u64 = 30 << 20;

pub struct Program {
    folder: PathBuf,
}
impl Program {
    pub fn in_folder(folder: &Path) -> Self {
        Self { folder: folder.into() }
    }
    pub fn yt_dlp(&self) -> PathBuf {
        self.folder.join(format!("yt-dlp{EXE}"))
    }
    /// YouTube needs a program that can run JavaScript. Deno gives it no access
    /// to files or the network.
    pub fn deno(&self) -> PathBuf {
        self.folder.join(format!("deno{EXE}"))
    }
    pub fn is_complete(&self) -> bool {
        self.yt_dlp().is_file() && self.deno().is_file()
    }

    /// The user's own settings, plugins, cookies and passwords are never used.
    pub fn command(&self) -> Command {
        let temp = self.folder.join("tmp");
        let _ = std::fs::create_dir_all(&temp);
        let mut c = Command::new(self.yt_dlp());
        c.args(["--ignore-config", "--no-plugin-dirs", "--no-cookies", "--no-cookies-from-browser"]);
        c.args(["--no-playlist", "--no-remote-components", "--no-js-runtimes", "--js-runtimes"]);
        c.arg(format!("deno:{}", self.deno().display()));
        c.arg("--cache-dir").arg(self.folder.join("cache"));
        c.args(["--socket-timeout", "20", "--color", "never", "--encoding", "utf-8"]);
        c.env("TMPDIR", &temp).env("TEMP", &temp).env("TMP", &temp);
        c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        c
    }

    /// Everything yt-dlp knows about one video.
    pub async fn read(&self, link: &str) -> Result<Vec<u8>> {
        let mut c = self.command();
        c.args(["--dump-single-json", "--", link]);
        let mut r = start(c)?;
        let errors = r.errors();
        let mut json = vec![];
        r.output().take(MOST_OUTPUT).read_to_end(&mut json).await.map_err(EngineError::from)?;
        if r.wait().await? { Ok(json) } else { Err(explain(&errors.await.unwrap_or_default())) }
    }
    pub async fn version(&self) -> Result<String> {
        let mut c = self.command();
        c.arg("--version");
        let mut r = start(c)?;
        let mut text = String::new();
        r.output().take(1000).read_to_string(&mut text).await.map_err(EngineError::from)?;
        if r.wait().await? { Ok(text.trim().into()) } else { Err(failed("site_failed", "yt-dlp did not start")) }
    }
}

/// A running program. Dropping it stops the program too.
pub struct Running {
    child: Child,
    ended: bool,
}

pub fn start(mut c: Command) -> Result<Running> {
    #[cfg(unix)]
    c.process_group(0);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no black window appears
    let child = c.spawn().map_err(|e| failed("site_failed", format!("yt-dlp could not be started: {e}")))?;
    Ok(Running { child, ended: false })
}

impl Running {
    pub fn output(&mut self) -> ChildStdout {
        self.child.stdout.take().expect("the output is taken once")
    }
    /// Reads messages all the time, so that the program never waits for us.
    pub fn errors(&mut self) -> JoinHandle<String> {
        let from = self.child.stderr.take().expect("the errors are taken once");
        tokio::spawn(async move {
            let (mut from, mut all, mut block) = (from, vec![], [0; 4096]);
            while let Ok(n @ 1..) = from.read(&mut block).await {
                all.extend_from_slice(&block[..n]);
                // The reason is at the end.
                if all.len() > 64 << 10 {
                    all.drain(..32 << 10);
                }
            }
            String::from_utf8_lossy(&all).into_owned()
        })
    }
    /// Returns whether it ended well.
    pub async fn wait(&mut self) -> Result<bool> {
        let status = self.child.wait().await.map_err(EngineError::from)?;
        self.ended = true;
        Ok(status.success())
    }
    pub async fn stop(&mut self) {
        self.signal(false);
        // It removes its own temporary files first.
        if tokio::time::timeout(Duration::from_secs(5), self.child.wait()).await.is_err() {
            self.signal(true);
            let _ = self.child.wait().await;
        }
        self.ended = true;
    }
    /// yt-dlp is two processes, and may have started FFmpeg or Deno. Stopping
    /// only the first one would leave the others running.
    fn signal(&self, hard: bool) {
        let Some(id) = self.child.id() else { return };
        #[cfg(unix)]
        {
            use rustix::process::{Pid, Signal, kill_process_group};
            if let Some(group) = i32::try_from(id).ok().and_then(Pid::from_raw) {
                let _ = kill_process_group(group, if hard { Signal::KILL } else { Signal::TERM });
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let _ = hard;
            let mut c = std::process::Command::new("taskkill");
            c.args(["/T", "/F", "/PID", &id.to_string()]).creation_flags(0x0800_0000);
            let _ = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        }
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        if !self.ended {
            self.signal(false);
        }
    }
}

/// Bytes so far, bytes in all, and the file they belong to.
pub fn progress(line: &str) -> Option<(u64, Option<u64>, &str)> {
    let mut parts = line.strip_prefix("UDM\t")?.splitn(3, '\t');
    let number = |s: &str| s.parse::<f64>().ok().map(|n| n as u64);
    let (got, all, file) = (number(parts.next()?)?, number(parts.next()?), parts.next()?.trim_end());
    (!file.ends_with(".vtt")).then_some((got, all, file))
}

/// Turns the program's message into one of the app's own reasons.
pub fn explain(errors: &str) -> ServiceError {
    let line = errors.lines().rev().find(|l| l.starts_with("ERROR:")).or(errors.lines().last()).unwrap_or_default();
    let low = line.to_lowercase();
    let has = |all: &[&str]| all.iter().any(|w| low.contains(w));
    let refused = |reason, protection| ServiceError::Refused(Refusal { reason, protection });
    // The order matters: some messages about bots also say "sign in".
    if has(&["not a bot", "429", "too many requests", "rate-limit", "rate limit"]) {
        failed("site_busy", "the website refuses more requests for now")
    } else if has(&["drm"]) {
        refused(Reason::DrmProtected, Some(Protection::Unknown))
    } else if has(&["live event", "is live", "premieres in"]) {
        refused(Reason::LiveStream, None)
    } else if has(&[
        "private",
        "sign in",
        "log in",
        "logged-in",
        "login",
        "members",
        "registered users",
        "cookies",
        "payment",
        "purchase",
        "rental",
    ]) {
        refused(Reason::LoginOrPaywall, None)
    } else if has(&["unavailable", "not available", "removed", "does not exist", "404", "no video", "terminated"]) {
        failed("video_unavailable", "the video is not available")
    } else if has(&["no space left"]) {
        EngineError::DiskFull.into()
    } else if has(&["timed out", "failed to resolve", "connection", "unable to connect", "network is unreachable"]) {
        EngineError::Incomplete.into()
    } else {
        // Links in the message can hold private tokens.
        let words = line.trim_start_matches("ERROR:").split_whitespace().filter(|w| !w.contains("://"));
        failed("site_failed", words.collect::<Vec<_>>().join(" ").chars().take(200).collect::<String>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explains_messages() {
        for (text, code) in [
            ("ERROR: [youtube] a: This video is unavailable", "video_unavailable"),
            ("ERROR: [youtube] a: Sign in to confirm you\u{2019}re not a bot. Use --cookies", "site_busy"),
            ("ERROR: [youtube] a: Sign in to confirm your age", "login_or_paywall"),
            ("ERROR: [youtube] a: Private video. Sign in if you", "login_or_paywall"),
            ("ERROR: [youtube] a: Join this channel to get access to members-only content", "login_or_paywall"),
            ("ERROR: [youtube] a: This video is DRM protected", "drm_protected"),
            ("ERROR: [youtube] a: This live event will begin in 2 hours", "live_stream"),
            ("ERROR: Unable to download webpage: <urlopen error timed out>", "incomplete"),
            ("WARNING: x\nERROR: [facebook] 1: Cannot parse data", "site_failed"),
            ("", "site_failed"),
        ] {
            assert_eq!(explain(text).code(), code, "{text}");
        }
        assert!(!explain("ERROR: bad https://a.b/?token=1 end").to_string().contains("token"));
    }

    #[test]
    fn reads_progress() {
        assert_eq!(progress("UDM\t10\t20\tmedia.f1.mp4"), Some((10, Some(20), "media.f1.mp4")));
        assert_eq!(progress("UDM\t10\tNA\ta b.mp4"), Some((10, None, "a b.mp4")));
        assert_eq!(progress("UDM\t10\t20\tmedia.en.vtt"), None);
        assert_eq!(progress("[download] 10%"), None);
    }
}
