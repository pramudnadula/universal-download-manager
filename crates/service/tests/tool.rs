//! Website downloads, with a small script in place of yt-dlp, and by hand with
//! the real one.
#![cfg(unix)]

use std::{
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use udm_core::{
    DownloadId, DownloadKind, DownloadState,
    policy::{Candidate, Reason},
};
use udm_engine::Tuning;
use udm_service::*;

const PAGE: &str = "https://www.youtube.com/watch?v=aqz-KE-bpKQ";
const INFO: &str = r#"{"_type":"video","title":"A film: part 1/2","duration":9,"live_status":"not_live","availability":"public",
 "subtitles":{"en":[{"ext":"vtt","name":"English"}]},
 "formats":[{"format_id":"18","ext":"mp4","height":360,"vcodec":"avc1","acodec":"mp4a","filesize":6,"protocol":"https"},
 {"format_id":"22","ext":"mp4","height":720,"vcodec":"avc1","acodec":"mp4a","filesize":6,"protocol":"https"}]}"#;

/// `read` runs when the app asks about a video, `save` when it downloads.
fn start(dir: &Path, read: &str, save: &str) -> Service {
    let tools = dir.join("tools");
    std::fs::create_dir_all(&tools).unwrap();
    std::fs::write(dir.join("info.json"), INFO).unwrap();
    let script = format!(
        "#!/bin/sh\nD='{}'\necho \"$*\" >> \"$D/calls\"\ncase \"$*\" in\n*--dump-single-json*) {read};;\n*) {save};;\nesac\n",
        dir.display()
    );
    for (name, text) in [("yt-dlp", script.as_str()), ("deno", "#!/bin/sh\n")] {
        std::fs::write(tools.join(name), text).unwrap();
        std::fs::set_permissions(tools.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let s = open(dir);
    s.store().set_setting("website_downloads", &true).unwrap();
    s.use_tools(&tools).unwrap();
    s
}
fn open(dir: &Path) -> Service {
    Service::start(Store::open(&dir.join("a.db")).unwrap(), &dir.join("dl"), Tuning::default()).unwrap()
}
const READ: &str = "cat \"$D/info.json\"";
const SAVE: &str = "printf 'UDM\\t3\\t6\\tmedia.mp4\\nUDM\\t6\\t6\\tmedia.mp4\\n'; printf 'abcdef' > media.mp4; case \"$*\" in *--write-subs*) echo WEBVTT > media.en.vtt;; esac";

fn candidate(url: &str) -> Candidate {
    Candidate {
        url: url.into(),
        kind: DownloadKind::File,
        page_origin: None,
        suggested_name: None,
        title: None,
        encrypted_media_seen: false,
    }
}
fn add(s: &Service, url: &str, pick: Option<Pick>) -> DownloadId {
    match s.add(candidate(url), AddOptions { pick, ..Default::default() }).unwrap() {
        Added::Accepted { id } => id,
        a => panic!("{a:?}"),
    }
}
async fn until(s: &Service, id: DownloadId, seconds: u64, f: impl Fn(&View) -> bool) -> View {
    for _ in 0..seconds * 20 {
        let v = s.get(id).unwrap();
        if f(&v) {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("still waiting: {:?}", s.get(id).unwrap());
}
async fn done(s: &Service, id: DownloadId, seconds: u64) -> View {
    until(s, id, seconds, |v| matches!(v.state, DownloadState::Completed | DownloadState::Failed)).await
}
fn calls(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join("calls")).unwrap_or_default().lines().map(Into::into).collect()
}

#[tokio::test]
async fn saves_what_was_picked_and_names_it_after_the_video() {
    let dir = tempfile::tempdir().unwrap();
    let s = start(dir.path(), READ, SAVE);
    let Options::Found(found) = s.options(candidate("https://youtu.be/aqz-KE-bpKQ?si=me"), false).await.unwrap() else {
        panic!()
    };
    assert_eq!(found.videos.iter().map(|v| v.height.unwrap()).collect::<Vec<_>>(), [720, 360]);
    let pick = Pick { video: Some("18".into()), subtitle: Some("en".into()), ..Default::default() };
    let v = done(&s, add(&s, PAGE, Some(pick.clone())), 10).await;
    assert_eq!((v.state, v.kind, &*v.name), (DownloadState::Completed, DownloadKind::Site, "A film_ part 1 2.mp4"));
    assert_eq!((v.received, v.total), (6, Some(6)));
    assert_eq!(std::fs::read(&v.path).unwrap(), b"abcdef");
    assert!(Path::new(&v.path).with_extension("vtt").exists());
    assert_eq!(std::fs::read_dir(dir.path().join("dl")).unwrap().count(), 2, "nothing else is left");

    let all = calls(dir.path());
    assert_eq!(all.len(), 2, "the app looked once for the list and the download");
    assert!(all[0].ends_with(&format!("--dump-single-json -- {PAGE}")), "without tracking: {}", all[0]);
    assert!(all[1].contains("--format=18 ") && all[1].contains("--sub-langs=en"));
    for c in &all {
        assert!(c.contains("--ignore-config") && c.contains("--no-cookies") && c.contains("--no-plugin-dirs"));
    }
    let again = s.add(candidate(PAGE), AddOptions { pick: Some(pick), ..Default::default() }).unwrap();
    assert!(matches!(again, Added::Duplicate { finished: true, .. }));
    // The kind survives a restart, and goes away with the download.
    drop(s);
    let s = open(dir.path());
    assert_eq!(s.get(v.id).unwrap().kind, DownloadKind::Site);
    s.remove(v.id).await.unwrap();
    assert_eq!(s.store().setting::<bool>(&format!("site.{}", v.id)).unwrap(), None);
}

#[tokio::test]
async fn a_pause_stops_every_process_and_the_download_continues() {
    let dir = tempfile::tempdir().unwrap();
    // Like yt-dlp, the script has a second process that does the work.
    let save = "if [ -f media.mp4.part ]; then printf def >> media.mp4.part; mv media.mp4.part media.mp4; else \
        printf abc > media.mp4.part; printf 'UDM\\t3\\t6\\tmedia.mp4\\n'; sleep 60 & echo $! > \"$D/worker\"; wait; fi";
    let s = start(dir.path(), READ, save);
    let id = add(&s, PAGE, None);
    until(&s, id, 10, |_| dir.path().join("worker").exists()).await;
    tokio::time::timeout(Duration::from_secs(5), s.pause(id)).await.unwrap().unwrap();
    let v = s.get(id).unwrap();
    assert_eq!((v.state, v.received, v.total), (DownloadState::Paused, 3, Some(6)));
    let worker = std::fs::read_to_string(dir.path().join("worker")).unwrap();
    let alive = || Command::new("kill").args(["-0", worker.trim()]).output().unwrap().status.success();
    for _ in 0..40 {
        if !alive() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!alive(), "the worker is still running");
    s.resume(id).unwrap();
    let v = done(&s, id, 10).await;
    assert_eq!(v.state, DownloadState::Completed, "{:?}", v.error_detail);
    assert_eq!(std::fs::read(v.path).unwrap(), b"abcdef");
}

#[tokio::test]
async fn cancel_deletes_unfinished_files() {
    let dir = tempfile::tempdir().unwrap();
    let s = start(dir.path(), READ, "printf abc > media.mp4.part; sleep 60");
    let id = add(&s, PAGE, None);
    until(&s, id, 10, |_| calls(dir.path()).len() == 2).await;
    s.cancel(id).await.unwrap();
    assert_eq!(std::fs::read_dir(dir.path().join("dl")).unwrap().count(), 0);
}

#[tokio::test]
async fn refusals_and_failures_keep_their_reason() {
    for (read, save, code) in [
        ("echo 'ERROR: [youtube] a: Private video. Sign in' >&2; exit 1", "", "login_or_paywall"),
        ("sed 's/\"not_live\"/\"is_live\"/' \"$D/info.json\"", "", "live_stream"),
        ("sed 's/\"height\"/\"has_drm\":true,\"height\"/g' \"$D/info.json\"", "", "drm_protected"),
        ("echo 'ERROR: [youtube] a: This video is unavailable' >&2; exit 1", "", "video_unavailable"),
        ("echo nonsense", "", "site_failed"),
        (READ, "echo 'ERROR: something new' >&2; exit 1", "site_failed"),
        (READ, "true", "site_failed"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let s = start(dir.path(), read, save);
        let v = done(&s, add(&s, PAGE, None), 10).await;
        assert_eq!((v.state, v.error_code.as_deref()), (DownloadState::Failed, Some(code)));
        assert!(
            std::fs::read_dir(dir.path().join("dl"))
                .unwrap()
                .all(|f| { f.unwrap().file_name().to_string_lossy().starts_with('.') })
        );
    }
}

#[tokio::test]
async fn works_only_after_it_was_turned_on_and_only_for_videos() {
    let dir = tempfile::tempdir().unwrap();
    let s = start(dir.path(), READ, SAVE);
    let refused = |s: &Service, c: Candidate| match s.add(c, AddOptions::default()).unwrap() {
        Added::NotAllowed { verdict } => verdict,
        a => panic!("{a:?}"),
    };
    assert_eq!(s.describe_site("https://www.youtube.com/", 0).await.unwrap().save, Save::OpenVideo);
    let other = |url: &str| Candidate { kind: DownloadKind::Site, ..candidate(url) };
    assert_eq!(refused(&s, other("https://vimeo.com/1084537")).reason, Reason::SiteNotAuthorised);
    assert_eq!(
        refused(&s, candidate("https://rr1.googlevideo.com/videoplayback?id=1")).reason,
        Reason::SiteNotAuthorised
    );
    let drm = Candidate { encrypted_media_seen: true, ..candidate(PAGE) };
    assert_eq!(refused(&s, drm).reason, Reason::DrmProtected);
    s.set_settings(Settings { blocked_hosts: vec!["youtube.com".into()], ..s.settings() }).unwrap();
    assert_eq!(refused(&s, candidate(PAGE)).reason, Reason::SiteNotPermitted);
    s.set_settings(Settings::default()).unwrap();

    let none = tempfile::tempdir().unwrap();
    assert_eq!((open(none.path()).websites(), s.websites()), (Websites::None, Websites::Ready));
    assert!(!s.turn_tools(false).await.unwrap().on);
    assert_eq!(s.websites(), Websites::Off);
    let v = refused(&s, candidate(PAGE));
    assert!(v.reason == Reason::SiteNotAuthorised && v.message.contains("turn on website downloads"), "{}", v.message);
    assert!(matches!(s.options(candidate(PAGE), false).await.unwrap(), Options::NotAllowed { .. }));
    assert!(calls(dir.path()).is_empty(), "nothing was started");
}

fn probe(file: &str, what: &str) -> String {
    let o = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", what, "-of", "csv=p=0", file])
        .output()
        .expect("ffprobe comes with FFmpeg");
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().replace('\n', " ")
}

fn unfinished(folder: &Path) -> u64 {
    let all = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let media = all.filter(|f| f.file_name().to_string_lossy().starts_with("media."));
    media.filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum()
}
async fn real(dir: &Path) -> Service {
    let s = open(dir);
    // Keep the programs between runs with this variable.
    let tools = std::env::var_os("UDM_TEST_TOOLS").map_or_else(|| dir.join("tools"), PathBuf::from);
    s.use_tools(&tools).unwrap();
    assert!(!s.tools().on);
    let t = s.turn_tools(true).await.unwrap();
    println!("installed {:?}", t.version);
    assert!(t.on && t.ffmpeg);
    s
}

/// Installs the real programs and saves real public videos. Run it by hand:
/// `cargo test -p udm-service --test tool -- --ignored --nocapture`.
#[tokio::test]
#[ignore = "uses the internet and fetches about 80 MB"]
async fn the_real_program_saves_real_videos() {
    let dir = tempfile::tempdir().unwrap();
    let s = real(dir.path()).await;

    let facebook = "https://www.facebook.com/watch/?v=10153231379946729";
    for (url, seconds) in [(PAGE, 635.0), (facebook, 74.0)] {
        let Options::Found(f) = s.options(candidate(url), false).await.unwrap() else { panic!("{url}") };
        for c in f.videos.iter().chain(&f.sounds) {
            println!("{url} {:?} {:?} {} {:?} {:?} {:?}", c.id, c.height, c.format, c.codec, c.size, c.name);
        }
        let small = f.videos.iter().filter(|v| v.size.is_none_or(|s| s < 60_000_000));
        let mut picks: Vec<_> = small.map(|v| (Pick { video: Some(v.id.clone()), ..Default::default() }, v)).collect();
        picks.extend(f.sounds.iter().map(|v| (Pick { sound: Some(v.id.clone()), ..Default::default() }, v)));
        for (pick, want) in picks {
            let v = done(&s, add(&s, url, Some(pick)), 180).await;
            assert_eq!(v.state, DownloadState::Completed, "{:?} {:?}", v.error_code, v.error_detail);
            let streams = probe(&v.path, "stream=codec_type,codec_name,height");
            let length: f64 = probe(&v.path, "format=duration").parse().unwrap();
            println!("  saved {} {:?} as {streams}, {length:.0} s", v.name, v.total);
            assert!((length - seconds).abs() < 3.0);
            assert!(streams.contains("audio"));
            assert_eq!(streams.contains("video"), want.height.is_some() || want.name.is_some());
            assert!(want.height.is_none_or(|h| streams.contains(&h.to_string())), "{streams}");
            assert!(v.path.ends_with(&want.format));
        }
    }
    for (url, code) in [("https://www.youtube.com/watch?v=aaaaaaaaaaa", "video_unavailable")] {
        let v = done(&s, add(&s, url, None), 60).await;
        assert_eq!(v.error_code.as_deref(), Some(code));
    }
}

#[tokio::test]
#[ignore = "uses the internet and fetches about 700 MB"]
async fn the_real_program_continues_after_a_pause() {
    let dir = tempfile::tempdir().unwrap();
    let s = real(dir.path()).await;
    // A pause in the middle of a larger video, and a WebM with joined sound.
    let Options::Found(f) = s.options(candidate(PAGE), false).await.unwrap() else { panic!() };
    for (height, format) in [(720, "mp4"), (1440, "webm")] {
        let want = f.videos.iter().find(|v| v.height == Some(height) && v.format == format).expect("it is listed");
        let id = add(&s, PAGE, Some(Pick { video: Some(want.id.clone()), ..Default::default() }));
        let size = || unfinished(&dir.path().join(format!("dl/.{id}.segments")));
        until(&s, id, 120, |_| size() > 20_000_000).await;
        s.pause(id).await.unwrap();
        let before = size();
        assert!(before > 20_000_000, "the pause kept the data");
        s.resume(id).unwrap();
        let least = std::cell::Cell::new(before);
        until(&s, id, 120, |v| {
            let now = size();
            least.set(least.get().min(now));
            now > before + 5_000_000 || v.state == DownloadState::Completed
        })
        .await;
        println!("  paused {height}p at {before}, never below {} after that", least.get());
        assert_eq!(least.get(), before, "it started again from the beginning");
        let v = done(&s, id, 900).await;
        assert_eq!(v.state, DownloadState::Completed, "{:?} {:?}", v.error_code, v.error_detail);
        let streams = probe(&v.path, "stream=codec_type,codec_name,height");
        let length: f64 = probe(&v.path, "format=duration").parse().unwrap();
        println!("  saved {} {:?} as {streams}, {length:.0} s", v.name, v.total);
        assert!(streams.contains(&height.to_string()) && streams.contains("audio") && v.path.ends_with(format));
        assert!((length - 635.0).abs() < 3.0);
    }
}
