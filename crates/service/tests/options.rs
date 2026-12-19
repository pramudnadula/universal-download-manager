//! Every option that the app lists must download, and FFmpeg must find in the
//! file what the list promised.

use std::{
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use udm_core::{DownloadId, DownloadKind, DownloadState, policy::Candidate};
use udm_engine::Tuning;
use udm_service::*;
use udm_testserver::{Resource, TestServer};

const MAKE: &str = r##"
set -e
V="-c:v libx264 -preset ultrafast -pix_fmt yuv420p -g 20 -bf 0"
run() { ffmpeg -nostdin -v error -y -f lavfi -i testsrc2=size=320x180:rate=10:duration=6 -f lavfi -i sine=frequency=440:duration=6 -f lavfi -i sine=frequency=880:duration=6 "$@"; }
HLS="-f hls -hls_time 2 -hls_playlist_type vod"
mkdir hls ts mux dash webm
for q in 180 90; do
  run -map 0:v $V -s $((q*16/9))x$q $HLS -hls_segment_type fmp4 -hls_fmp4_init_filename v$q.mp4 -hls_segment_filename hls/v$q-%d.m4s hls/v$q.m3u8
  run -map 0:v $V -s $((q*16/9))x$q $HLS -hls_segment_filename ts/v$q-%d.ts ts/v$q.m3u8
  run -map 0:v -map 1:a $V -s $((q*16/9))x$q -c:a aac $HLS -hls_segment_filename mux/v$q-%d.ts mux/v$q.m3u8
done
for n in 1 2; do
  run -map $n:a -c:a aac $HLS -hls_segment_type fmp4 -hls_fmp4_init_filename s$n.mp4 -hls_segment_filename hls/s$n-%d.m4s hls/s$n.m3u8
  run -map $n:a -c:a aac $HLS -hls_segment_filename ts/s$n-%d.ts ts/s$n.m3u8
done
run -map 0:v -map 0:v -map 1:a -map 2:a $V -s:v:0 320x180 -s:v:1 160x90 -c:a aac -metadata:s:a:0 language=eng -metadata:s:a:1 language=fra -f dash -seg_duration 2 -adaptation_sets "id=0,streams=0,1 id=1,streams=2 id=2,streams=3" dash/all.mpd
run -map 0:v -map 1:a -c:v libvpx -deadline realtime -g 20 -s 320x180 -c:a libopus -f dash -dash_segment_type webm -seg_duration 2 -adaptation_sets "id=0,streams=v id=1,streams=a" webm/all.mpd
run -map 0:v -map 1:a $V -c:a aac file.mp4
"##;

fn ffmpeg_works() -> bool {
    Command::new("ffmpeg").arg("-version").output().is_ok() && Command::new("ffprobe").arg("-version").output().is_ok()
}

/// The streams, on a server of our own. Their pictures and tones are generated.
async fn site(dir: &Path) -> TestServer {
    let made = Command::new("sh").args(["-c", MAKE]).current_dir(dir).output().unwrap();
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    let web = TestServer::start().await;
    let mut left = vec![dir.to_path_buf()];
    while let Some(d) = left.pop() {
        for e in std::fs::read_dir(d).unwrap().map(|e| e.unwrap().path()) {
            if e.is_dir() {
                left.push(e);
            } else {
                web.put(
                    &format!("/{}", e.strip_prefix(dir).unwrap().display()),
                    Resource::new(std::fs::read(e).unwrap()),
                );
            }
        }
    }
    let put = |path: &str, text: String| web.put(path, Resource::new(text.into_bytes()));
    for d in ["hls", "ts"] {
        let sound = |n: u8, lang: &str, name: &str| {
            format!(
                "#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"s\",LANGUAGE=\"{lang}\",NAME=\"{name}\",DEFAULT={},URI=\"s{n}.m3u8\"\n",
                if n == 1 { "YES" } else { "NO" }
            )
        };
        let video = |q: u32, rate: u32| {
            format!(
                "#EXT-X-STREAM-INF:BANDWIDTH={rate},RESOLUTION={}x{q},FRAME-RATE=10,CODECS=\"avc1.42c00c,mp4a.40.2\",AUDIO=\"s\",SUBTITLES=\"t\"\nv{q}.m3u8\n",
                q * 16 / 9
            )
        };
        put(
            &format!("/{d}/all.m3u8"),
            format!(
                "#EXTM3U\n{}{}#EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID=\"t\",LANGUAGE=\"de\",NAME=\"Deutsch\",URI=\"t.m3u8\"\n{}{}",
                sound(1, "en", "English"),
                sound(2, "fr", "French"),
                video(180, 500_000),
                video(90, 250_000)
            ),
        );
        put(
            &format!("/{d}/t.m3u8"),
            "#EXTM3U\n#EXT-X-TARGETDURATION:3\n#EXTINF:3,\nt0.vtt\n#EXTINF:3,\nt1.vtt\n#EXT-X-ENDLIST\n".into(),
        );
        put(&format!("/{d}/t0.vtt"), "WEBVTT\n\n00:01.000 --> 00:02.000\nEins\n".into());
        put(&format!("/{d}/t1.vtt"), "WEBVTT\n\n00:04.000 --> 00:05.000\nZwei\n".into());
    }
    put(
        "/mux/all.m3u8",
        "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=600000,RESOLUTION=320x180\nv180.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=300000,RESOLUTION=160x90\nv90.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=200000,RESOLUTION=640x360\ngone.m3u8\n".into(),
    );
    web
}

fn open(dir: &Path) -> Service {
    let t = Tuning { first_wait: Duration::from_millis(5), retries: 1, ..Default::default() };
    Service::start(Store::open(&dir.join("a.db")).unwrap(), &dir.join("dl"), t).unwrap()
}
fn candidate(url: String) -> Candidate {
    Candidate {
        url,
        kind: DownloadKind::File,
        page_origin: Some("https://videos.example".into()),
        suggested_name: None,
        title: Some("My film: part 1.5".into()),
        encrypted_media_seen: false,
    }
}
fn with(pick: Pick) -> AddOptions {
    AddOptions { private_address_confirmed: true, pick: Some(pick), ..Default::default() }
}
async fn until(s: &Service, id: DownloadId, want: DownloadState) -> View {
    let mut e = s.events();
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let v = s.get(id).unwrap();
            assert!(
                want == DownloadState::Failed || v.state != DownloadState::Failed,
                "{:?} {:?}",
                v.error_code,
                v.error_detail
            );
            if v.state == want {
                return v;
            }
            let _ = tokio::time::timeout(Duration::from_millis(50), e.recv()).await;
        }
    })
    .await
    .unwrap()
}
async fn get(s: &Service, url: String, pick: Pick) -> View {
    let Added::Accepted { id } = s.add(candidate(url), with(pick.clone())).unwrap() else { panic!("{pick:?}") };
    until(s, id, DownloadState::Completed).await
}
async fn found(s: &Service, url: String) -> Found {
    match s.options(candidate(url), true).await.unwrap() {
        Options::Found(f) => f,
        Options::NotAllowed { verdict } => panic!("{verdict:?}"),
    }
}

struct Probe {
    height: Option<u64>,
    video: Option<String>,
    sound: Option<String>,
    seconds: f64,
}
fn probe(file: &str) -> Probe {
    let o = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,codec_name,height:format=duration",
            "-of",
            "json",
            file,
        ])
        .output()
        .unwrap();
    assert!(o.status.success() && o.stderr.is_empty(), "{file}: {}", String::from_utf8_lossy(&o.stderr));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    let all = v["streams"].as_array().unwrap();
    let of = |kind: &str| all.iter().find(|s| s["codec_type"] == kind);
    let name = |kind: &str| of(kind).map(|s| s["codec_name"].as_str().unwrap().to_string());
    Probe {
        height: of("video").and_then(|s| s["height"].as_u64()),
        video: name("video"),
        sound: name("audio"),
        seconds: v["format"]["duration"].as_str().unwrap().parse().unwrap(),
    }
}
/// The loudest tone, found by asking FFmpeg how much is left around it.
fn tone(file: &str) -> u32 {
    let level = |hz: u32| -> f64 {
        let o = Command::new("ffmpeg")
            .args(["-nostdin", "-hide_banner", "-i", file, "-map", "0:a:0", "-af"])
            .arg(format!("bandpass=f={hz}:width_type=h:w=40,volumedetect"))
            .args(["-f", "null", "-"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&o.stderr).into_owned();
        text.split("mean_volume: ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap()
    };
    if level(440) > level(880) { 440 } else { 880 }
}

#[tokio::test(flavor = "multi_thread")]
async fn every_listed_option_downloads_as_promised() {
    if !ffmpeg_works() {
        println!("FFmpeg is not installed, so the options were not tested");
        return;
    }
    let (dir, media) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let web = site(media.path()).await;
    let s = open(dir.path());
    // Path, heights, ending, video codec, and the tone of each sound track.
    type Case = (&'static str, &'static [u64], &'static str, &'static str, &'static [u32]);
    let cases: [Case; 6] = [
        ("/hls/all.m3u8", &[180, 90], "mp4", "h264", &[440, 880]),
        ("/ts/all.m3u8", &[180, 90], "mp4", "h264", &[440, 880]),
        ("/mux/all.m3u8", &[180, 90], "ts", "h264", &[]),
        ("/mux/v180.m3u8", &[180], "ts", "h264", &[]),
        ("/dash/all.mpd", &[180, 90], "mp4", "h264", &[440, 880]),
        ("/webm/all.mpd", &[180], "webm", "vp8", &[440]),
    ];
    let mut checked = 0;
    for (path, heights, ending, codec, tones) in cases {
        let f = found(&s, web.url(path)).await;
        assert_eq!(f.videos.len(), heights.len(), "{path}: {:?}", f.videos);
        assert_eq!(f.sounds.len(), tones.len(), "{path}: {:?}", f.sounds);
        assert!(f.seconds.is_some_and(|n| (5..=6).contains(&n)), "{path}: {:?}", f.seconds);
        for (o, height) in f.videos.iter().zip(heights) {
            if f.videos.len() > 1 {
                assert_eq!(o.height, Some(*height), "{path}");
            }
            assert_eq!(o.format, ending, "{path}");
            // Every sound track can be picked for every quality.
            let sounds: Vec<_> = if tones.len() > 1 {
                f.sounds.iter().zip(tones).map(|(s, t)| (Some(s.id.clone()), *t)).collect()
            } else {
                vec![(None, 440)]
            };
            for (sound, hz) in sounds {
                let v = get(&s, web.url(path), Pick { video: Some(o.id.clone()), sound, ..Default::default() }).await;
                assert!(v.name.starts_with("My film_ part 1.5") && v.name.ends_with(ending), "{path}: {}", v.name);
                let p = probe(&v.path);
                assert_eq!((p.height, p.video.as_deref()), (Some(*height), Some(codec)), "{path}");
                assert!(p.sound.is_some() && (p.seconds - 6.0).abs() < 0.3, "{path}: {:?} {}", p.sound, p.seconds);
                assert_eq!(tone(&v.path), hz, "{path}");
                if let (Some(size), Some(total)) = (o.size.filter(|_| o.exact), v.total) {
                    assert_eq!(size, total, "{path}");
                }
                checked += 1;
            }
        }
        for (o, hz) in f.sounds.iter().zip(tones) {
            let v = get(&s, web.url(path), Pick { sound: Some(o.id.clone()), ..Default::default() }).await;
            let p = probe(&v.path);
            assert!(v.name.ends_with(&o.format), "{path}: {} {}", v.name, o.format);
            assert!(p.video.is_none() && p.sound.is_some() && (p.seconds - 6.0).abs() < 0.3, "{path}: {}", p.seconds);
            assert_eq!(tone(&v.path), *hz, "{path}");
            checked += 1;
        }
        println!("{path}: {:?} {:?}", f.videos, f.sounds);
    }
    println!("{checked} files checked");

    let f = found(&s, web.url("/hls/all.m3u8")).await;
    assert_eq!((f.subtitles.len(), f.subtitles[0].language.as_deref()), (1, Some("de")));
    let pick =
        Pick { video: Some(f.videos[1].id.clone()), subtitle: Some(f.subtitles[0].id.clone()), ..Default::default() };
    let v = get(&s, web.url("/hls/all.m3u8"), pick).await;
    let words = std::fs::read_to_string(PathBuf::from(&v.path).with_extension("vtt")).unwrap();
    assert!(words.contains("Eins") && words.contains("00:04.000 --> 00:05.000\nZwei"), "{words}");

    let f = found(&s, web.url("/file.mp4")).await;
    let v = get(&s, web.url("/file.mp4"), Pick::default()).await;
    assert_eq!((f.videos[0].format.as_str(), f.videos[0].size, f.videos[0].exact), ("mp4", v.total, true));
    assert_eq!(probe(&v.path).height, Some(180));

    // The website learns its own name and nothing else about the page.
    for r in web.seen() {
        assert_eq!(r.headers.get("referer"), None, "a secure page is not named to an insecure address");
        assert!(!r.headers.contains_key("cookie"));
    }
    let hidden = std::fs::read_dir(dir.path().join("dl"))
        .unwrap()
        .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().starts_with('.'));
    assert_eq!(hidden.count(), 0, "nothing unfinished is left");
}

#[tokio::test]
async fn the_server_learns_the_website_but_not_the_page() {
    let (dir, web) = (tempfile::tempdir().unwrap(), TestServer::start().await);
    web.put("/a.mp4", Resource::new(vec![1; 5000]));
    let s = open(dir.path());
    let c =
        Candidate { page_origin: Some("http://videos.example/private?user=me".into()), ..candidate(web.url("/a.mp4")) };
    let Added::Accepted { id } = s.add(c, with(Pick::default())).unwrap() else { panic!() };
    until(&s, id, DownloadState::Completed).await;
    let seen = web.seen();
    assert!(!seen.is_empty() && seen.iter().all(|r| r.headers["referer"] == "http://videos.example/"));
}

#[tokio::test]
async fn the_same_media_is_not_added_twice_by_accident() {
    let (dir, web) = (tempfile::tempdir().unwrap(), TestServer::start().await);
    web.put("/a.mp4", Resource::new(vec![1; 5000]));
    let s = open(dir.path());
    let add = |query: &str, o: AddOptions| s.add(candidate(format!("{}{query}", web.url("/a.mp4"))), o).unwrap();
    let Added::Accepted { id } = add("?id=1&Expires=1&Signature=x", with(Pick::default())) else { panic!() };
    let v = until(&s, id, DownloadState::Completed).await;
    assert_eq!(v.name, "My film_ part 1.5.mp4");
    let Added::Duplicate { id: old, name, finished } = add("?id=1&Expires=2&Signature=y", with(Pick::default())) else {
        panic!()
    };
    assert_eq!((old, name, finished), (id, v.name, true));
    assert!(matches!(add("?id=2", with(Pick::default())), Added::Accepted { .. }), "another video");
    let twice = AddOptions { allow_duplicate: true, ..with(Pick::default()) };
    assert!(matches!(add("?id=1", twice), Added::Accepted { .. }));
    // Once every copy is gone from the folder, a new download is no duplicate.
    for v in s.list().unwrap() {
        s.remove(v.id).await.unwrap();
    }
    assert!(matches!(add("?id=1", with(Pick::default())), Added::Accepted { .. }));
}

#[tokio::test]
async fn a_newer_link_from_the_browser_continues_a_failed_download() {
    let (dir, web) = (tempfile::tempdir().unwrap(), TestServer::start().await);
    let refuse = || {
        let mut r = Resource::new(vec![7; 5000]);
        r.fixed_status = Some(403);
        r
    };
    web.put("/a.mp4", refuse());
    let s = open(dir.path());
    let url = |n: u8| format!("{}?id=1&Expires={n}&Signature=s{n}", web.url("/a.mp4"));
    let ask = |n: u8| AddOptions { request_key: Some(format!("chromium:me:{n}")), ..with(Pick::default()) };
    let Added::Accepted { id } = s.add(candidate(url(1)), ask(1)).unwrap() else { panic!() };
    assert_eq!(until(&s, id, DownloadState::Failed).await.error_code.as_deref(), Some("forbidden"));
    assert!(!s.renew_link(id, &url(2), "chromium:other:").unwrap(), "another extension");
    assert!(!s.renew_link(id, &web.url("/b.mp4"), "chromium:me:").unwrap(), "another video");
    assert_eq!(s.get(id).unwrap().state, DownloadState::Failed);
    web.put("/a.mp4", Resource::new(vec![7; 5000]));
    assert!(s.renew_link(id, &url(2), "chromium:me:").unwrap());
    until(&s, id, DownloadState::Completed).await;
    assert!(!s.renew_link(id, &url(3), "chromium:me:").unwrap(), "it is finished");

    // A second click on the page does the same.
    web.put("/c.mp4", refuse());
    let url = |n: u8| format!("{}?Expires={n}", web.url("/c.mp4"));
    let Added::Accepted { id } = s.add(candidate(url(1)), ask(4)).unwrap() else { panic!() };
    until(&s, id, DownloadState::Failed).await;
    web.put("/c.mp4", Resource::new(vec![7; 5000]));
    assert!(matches!(s.add(candidate(url(2)), ask(5)).unwrap(), Added::Accepted { id: same } if same == id));
    until(&s, id, DownloadState::Completed).await;
}

#[tokio::test]
async fn protected_streams_have_no_options() {
    let (dir, web) = (tempfile::tempdir().unwrap(), TestServer::start().await);
    let put = |path: &str, text: &str| web.put(path, Resource::new(text.as_bytes().to_vec()));
    put(
        "/all.m3u8",
        "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=2,RESOLUTION=2x720\na.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=1,RESOLUTION=2x360\nb.m3u8\n",
    );
    put(
        "/a.m3u8",
        "#EXTM3U\n#EXT-X-TARGETDURATION:4\n#EXT-X-KEY:METHOD=AES-128,URI=\"key\"\n#EXTINF:4,\n1.ts\n#EXT-X-ENDLIST\n",
    );
    put("/b.m3u8", "#EXTM3U\n#EXT-X-TARGETDURATION:4\n#EXTINF:4,\n1.ts\n#EXT-X-ENDLIST\n");
    let s = open(dir.path());
    let Options::NotAllowed { verdict } = s.options(candidate(web.url("/all.m3u8")), true).await.unwrap() else {
        panic!()
    };
    assert_eq!(verdict.reason.code(), "encrypted_stream", "one protected quality refuses the stream");
    assert!(!web.seen().iter().any(|r| r.path.contains("key") || r.path.contains(".ts")));
    web.clear_seen();
    let Options::NotAllowed { verdict } = s.options(candidate(web.url("/all.m3u8")), false).await.unwrap() else {
        panic!()
    };
    assert_eq!(verdict.reason.code(), "private_address");
    assert!(web.seen().is_empty() && s.list().unwrap().is_empty());
}
