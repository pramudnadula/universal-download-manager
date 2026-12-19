use std::{path::Path, time::Duration};
use udm_core::{DownloadId, DownloadKind, DownloadState, policy::Candidate};
use udm_engine::Tuning;
use udm_service::*;
use udm_testserver::{Resource, TestServer};

const NAMES: [&str; 5] = ["init.mp4", "1.m4s", "2.m4s", "3.m4s", "4.m4s"];
fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hls").join(name)).unwrap()
}
async fn site() -> TestServer {
    let web = TestServer::start().await;
    for n in NAMES.into_iter().chain(["media.m3u8"]) {
        web.put(&format!("/v/{n}"), Resource::new(fixture(n)));
    }
    web
}
fn text(web: &TestServer, path: &str, body: &str) {
    web.put(path, Resource::new(body.as_bytes().to_vec()));
}
fn open(dir: &Path) -> Service {
    let t = Tuning { first_wait: Duration::from_millis(5), retries: 2, ..Default::default() };
    Service::start(Store::open(&dir.join("a.db")).unwrap(), &dir.join("dl"), t).unwrap()
}
fn add(s: &Service, url: &str) -> DownloadId {
    let c = Candidate {
        url: url.into(),
        kind: DownloadKind::File,
        page_origin: None,
        suggested_name: None,
        title: None,
        encrypted_media_seen: false,
    };
    match s.add(c, AddOptions { private_address_confirmed: true, ..Default::default() }).unwrap() {
        Added::Accepted { id } => id,
        a => panic!("{a:?}"),
    }
}
async fn done(s: &Service, id: DownloadId) -> View {
    let mut e = s.events();
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let v = s.get(id).unwrap();
            if matches!(v.state, DownloadState::Completed | DownloadState::Failed) {
                return v;
            }
            let _ = tokio::time::timeout(Duration::from_millis(50), e.recv()).await;
        }
    })
    .await
    .unwrap()
}
fn whole() -> Vec<u8> {
    NAMES.iter().flat_map(|n| fixture(n)).collect()
}
fn left(dir: &Path) -> usize {
    std::fs::read_dir(dir.join("dl"))
        .unwrap()
        .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().starts_with('.'))
        .count()
}

#[tokio::test]
async fn hls_and_dash_give_the_same_video() {
    let (dir, web) = (tempfile::tempdir().unwrap(), site().await);
    text(&web, "/v/master.m3u8", "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1,RESOLUTION=320x180\nmedia.m3u8\n");
    text(
        &web,
        "/v/film.mpd",
        "<MPD type=\"static\" mediaPresentationDuration=\"PT8S\"><Period><AdaptationSet mimeType=\"video/mp4\"><SegmentTemplate duration=\"2\" media=\"$Number$.m4s\" initialization=\"init.mp4\"/><Representation id=\"1\" height=\"180\" bandwidth=\"1\"/></AdaptationSet></Period></MPD>",
    );
    let s = open(dir.path());
    for (path, name) in [("/v/master.m3u8", "video.mp4"), ("/v/film.mpd", "film.mp4")] {
        let v = done(&s, add(&s, &web.url(path))).await;
        assert_eq!(
            (v.state, v.name.as_str(), v.total),
            (DownloadState::Completed, name, Some(whole().len() as u64)),
            "{:?}",
            v.error_detail
        );
        assert!(std::fs::read(v.path).unwrap() == whole());
    }
    assert_eq!(left(dir.path()), 0);
}

#[tokio::test]
async fn protected_media_is_refused_before_its_content_is_fetched() {
    let (dir, web) = (tempfile::tempdir().unwrap(), site().await);
    let list = String::from_utf8(fixture("media.m3u8")).unwrap();
    text(&web, "/v/aes.m3u8", &list.replace("#EXTINF", "#EXT-X-KEY:METHOD=AES-128,URI=\"key\"\n#EXTINF"));
    text(
        &web,
        "/v/fp.m3u8",
        &list.replace(
            "#EXTINF",
            "#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://x\",KEYFORMAT=\"com.apple.streamingkeydelivery\"\n#EXTINF",
        ),
    );
    text(&web, "/v/live.m3u8", &list.replace("#EXT-X-ENDLIST", ""));
    // The playlist looks clean, but the media header says it is encrypted.
    let mut hidden = fixture("init.mp4");
    let at = hidden.windows(4).position(|w| w == b"avc1").unwrap();
    hidden[at..at + 4].copy_from_slice(b"encv");
    web.put("/v/hidden.mp4", Resource::new(hidden));
    text(&web, "/v/hidden.m3u8", &list.replace("init.mp4", "hidden.mp4"));
    let s = open(dir.path());
    for (path, code) in
        [("aes", "encrypted_stream"), ("fp", "drm_protected"), ("live", "live_stream"), ("hidden", "drm_protected")]
    {
        let v = done(&s, add(&s, &web.url(&format!("/v/{path}.m3u8")))).await;
        assert_eq!((v.state, v.error_code.as_deref()), (DownloadState::Failed, Some(code)), "{path}");
    }
    assert!(
        !web.seen().iter().any(|r| r.path.ends_with(".m4s") || r.path.ends_with("key")),
        "no content and no key was requested"
    );
    assert_eq!(left(dir.path()), 0);
}

#[tokio::test]
async fn a_paused_stream_keeps_its_finished_segments() {
    let (dir, web) = (tempfile::tempdir().unwrap(), site().await);
    let mut slow = Resource::new(fixture("4.m4s"));
    (slow.fail_times, slow.fail_status) = (1000, 503);
    web.put("/v/4.m4s", slow);
    let s = open(dir.path());
    let id = add(&s, &web.url("/v/media.m3u8"));
    let v = done(&s, id).await;
    // How many segments finished before the failure depends on timing, but the
    // app must report and reuse exactly those.
    let folder = dir.path().join("dl").join(format!(".{id}.segments"));
    let kept: Vec<u64> = std::fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap())
        .filter(|e| e.path().extension().is_some_and(|x| x == "seg"))
        .map(|e| e.metadata().unwrap().len())
        .collect();
    assert!(!kept.is_empty());
    assert_eq!((v.error_code.as_deref(), v.received), (Some("site_busy"), kept.iter().sum()));
    web.put("/v/4.m4s", Resource::new(fixture("4.m4s")));
    web.clear_seen();
    s.resume(id).unwrap();
    let v = done(&s, id).await;
    assert!(std::fs::read(v.path).unwrap() == whole());
    assert_eq!(web.seen().len(), 1 + NAMES.len() - kept.len(), "only the playlist and the missing segments");
}

#[tokio::test]
async fn the_chosen_quality_is_listed_and_downloaded() {
    let (dir, web) = (tempfile::tempdir().unwrap(), site().await);
    let list = String::from_utf8(fixture("media.m3u8")).unwrap();
    text(&web, "/v/low.m3u8", &list.replace("4.m4s", "3.m4s"));
    text(
        &web,
        "/v/all.m3u8",
        "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=9,RESOLUTION=1920x1080\nmedia.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=1,RESOLUTION=640x360\nlow.m3u8\n",
    );
    text(&web, "/v/aes.m3u8", &list.replace("#EXTINF", "#EXT-X-KEY:METHOD=AES-128,URI=\"key\"\n#EXTINF"));
    let s = open(dir.path());
    let candidate = |path: &str| Candidate {
        url: web.url(path),
        kind: DownloadKind::File,
        page_origin: None,
        suggested_name: None,
        title: None,
        encrypted_media_seen: false,
    };
    let Qualities::Found { heights } = s.qualities(candidate("/v/all.m3u8"), true).await.unwrap() else { panic!() };
    assert_eq!(heights, [1080, 360]);
    let reason = |q| match q {
        Qualities::NotAllowed { verdict } => verdict.reason.code(),
        q => panic!("{q:?}"),
    };
    assert_eq!(reason(s.qualities(candidate("/v/aes.m3u8"), true).await.unwrap()), "encrypted_stream");
    web.clear_seen();
    assert_eq!(reason(s.qualities(candidate("/v/all.m3u8"), false).await.unwrap()), "private_address");
    assert!(web.seen().is_empty(), "a local address is not contacted without confirmation");
    assert!(s.list().unwrap().is_empty());

    for (max_height, last) in [(Some(360), "3.m4s"), (Some(1080), "4.m4s"), (None, "4.m4s")] {
        let o = AddOptions { private_address_confirmed: true, max_height, ..Default::default() };
        let Added::Accepted { id } = s.add(candidate("/v/all.m3u8"), o).unwrap() else { panic!() };
        let v = done(&s, id).await;
        let want: Vec<u8> = ["init.mp4", "1.m4s", "2.m4s", "3.m4s", last].iter().flat_map(|n| fixture(n)).collect();
        assert!(std::fs::read(v.path).unwrap() == want, "{max_height:?} {:?}", v.error_detail);
    }
}

/// What FFmpeg decodes from one track of a file, as a checksum.
fn decoded(file: &Path, track: &str) -> String {
    let o = std::process::Command::new(std::env::var_os("UDM_FFMPEG").unwrap_or("ffmpeg".into()))
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(file)
        .args(["-map", track, "-f", "md5", "-"])
        .output()
        .unwrap();
    assert!(o.status.success() && o.stderr.is_empty(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout).unwrap()
}

/// Run with `UDM_FFMPEG=/missing` to test a computer without FFmpeg.
#[tokio::test]
async fn separate_sound_and_video_are_joined() {
    let (dir, web) = (tempfile::tempdir().unwrap(), TestServer::start().await);
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/separate");
    for e in std::fs::read_dir(&from).unwrap().map(|e| e.unwrap()) {
        let path = format!("/s/{}", e.file_name().to_string_lossy());
        web.put(&path, Resource::new(std::fs::read(e.path()).unwrap()));
    }
    for (name, end) in [("mp4", ""), ("ts", "-ts")] {
        text(
            &web,
            &format!("/s/{name}.m3u8"),
            &format!(
                "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",NAME=\"en\",DEFAULT=YES,URI=\"sound{end}.m3u8\"\n#EXT-X-STREAM-INF:BANDWIDTH=1,AUDIO=\"a\"\nvideo{end}.m3u8\n"
            ),
        );
    }
    // FFmpeg cannot always read DASH lists, so each DASH track is put together here.
    let track = |n: u8| {
        let parts = [format!("init-stream{n}"), format!("chunk-stream{n}-00001"), format!("chunk-stream{n}-00002")];
        let all = parts.iter().flat_map(|p| std::fs::read(from.join(format!("{p}.m4s"))).unwrap()).collect::<Vec<_>>();
        let file = dir.path().join(format!("track{n}.mp4"));
        std::fs::write(&file, all).unwrap();
        file
    };
    let s = open(dir.path());
    for (path, video, sound) in [
        ("mp4.m3u8", from.join("video.m3u8"), from.join("sound.m3u8")),
        ("ts.m3u8", from.join("video-ts.m3u8"), from.join("sound-ts.m3u8")),
        ("dash.mpd", track(0), track(1)),
    ] {
        let v = done(&s, add(&s, &web.url(&format!("/s/{path}")))).await;
        if v.error_code.as_deref() == Some("ffmpeg_missing") {
            println!("{path}: FFmpeg is not installed, so joining was not tested");
            continue;
        }
        assert_eq!(v.state, DownloadState::Completed, "{path}: {:?}", v.error_detail);
        let file = Path::new(&v.path);
        assert_eq!(file.extension().unwrap(), "mp4", "{path}");
        assert_eq!(&std::fs::read(file).unwrap()[4..8], b"ftyp", "{path}");
        assert_eq!(decoded(file, "0:v"), decoded(&video, "0:v"), "{path}");
        assert_eq!(decoded(file, "0:a"), decoded(&sound, "0:a"), "{path}");
        println!("{path}: joined");
    }
    assert_eq!(left(dir.path()), 0);
}
