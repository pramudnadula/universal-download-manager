use serde_json::{Value, json};
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{
    io::AsyncWriteExt,
    process::{Child, Command},
};
use udm_engine::Tuning;
use udm_link::{
    protocol::Client,
    read_frame,
    register::{self, Browser, Place},
    server::Link,
    transport, write_frame,
};
use udm_service::{Service, Store};

const ID: &str = "abcdefghijklmnopabcdefghijklmnop";

fn app(dir: &Path) -> (Service, Link) {
    let s = Service::start(Store::open(&dir.join("a.db")).unwrap(), &dir.join("dl"), Tuning::default()).unwrap();
    let l = Link::start(s.clone(), &dir.join("link.sock")).unwrap();
    (s, l)
}
/// The real host program, started the way a browser starts it.
struct Browserish(Child);
impl Browserish {
    fn start(dir: &Path) -> Self {
        Self(
            Command::new(env!("CARGO_BIN_EXE_udm-host"))
                .arg(format!("chrome-extension://{ID}/"))
                .env("UDM_DATA_DIR", dir)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .unwrap(),
        )
    }
    async fn ask(&mut self, v: Value) -> Value {
        write_frame(self.0.stdin.as_mut().unwrap(), &serde_json::to_vec(&v).unwrap()).await.unwrap();
        let r =
            tokio::time::timeout(Duration::from_secs(10), read_frame(self.0.stdout.as_mut().unwrap())).await.unwrap();
        serde_json::from_slice(&r.unwrap().unwrap()).unwrap()
    }
}
fn propose(id: &str, url: &str) -> Value {
    json!({"v":1,"requestId":id,"type":"propose","candidate":{"url":url,"kind":"file"}})
}

#[tokio::test]
async fn an_extension_needs_approval_and_stays_inside_its_limits() {
    let dir = tempfile::tempdir().unwrap();
    let mut b = Browserish::start(dir.path());
    let hello = json!({"v":1,"requestId":"1","type":"hello","extensionVersion":"0.1.0"});
    assert_eq!(b.ask(hello.clone()).await["code"], "app_not_running");
    let (s, link) = app(dir.path());
    let r = b.ask(hello.clone()).await;
    assert_eq!((&r["type"], &r["approved"], &r["requestId"]), (&json!("ready"), &json!(false), &json!("1")));
    assert_eq!(b.ask(propose("2", "https://example.com/a.zip")).await["code"], "not_approved");
    let look =
        json!({"v":1,"requestId":"2a","type":"inspect","candidate":{"url":"https://example.com/a.m3u8","kind":"hls"}});
    assert_eq!(b.ask(look).await["code"], "not_approved");
    assert!(s.list().unwrap().is_empty());

    let stranger = Client { browser: "chromium".into(), extension_id: "never-asked".into() };
    link.decide(&stranger, true).unwrap();
    assert!(!s.store().client_approved("chromium", "never-asked").unwrap());
    let asked = link.waiting();
    assert_eq!(asked, [Client { browser: "chromium".into(), extension_id: ID.into() }]);
    link.decide(&asked[0], true).unwrap();
    assert_eq!(b.ask(hello).await["approved"], true);

    // A local address cannot be confirmed from the browser.
    let r = b.ask(propose("3", "http://127.0.0.1:9/a.zip")).await;
    assert_eq!((&r["type"], &r["verdict"]["reason"]), (&json!("verdict"), &json!("private_address")));
    let mut sneaky = propose("4", "http://127.0.0.1:9/a.zip");
    sneaky["candidate"]["privateAddressConfirmed"] = json!(true);
    assert_eq!(b.ask(sneaky).await["code"], "bad_request");
    let mut drm = propose("5", "https://example.com/a.mp4");
    drm["candidate"]["encryptedMediaSeen"] = json!(true);
    assert_eq!(b.ask(drm).await["verdict"]["reason"], "drm_protected");

    let inspect =
        |id: &str, url: &str| json!({"v":1,"requestId":id,"type":"inspect","candidate":{"url":url,"kind":"hls"}});
    assert_eq!(b.ask(inspect("5a", "http://127.0.0.1:9/a.m3u8")).await["verdict"]["reason"], "private_address");
    assert_eq!(b.ask(inspect("5b", "https://example.invalid/a.m3u8")).await["code"], "unreachable");
    assert!(s.list().unwrap().is_empty(), "looking at a stream adds nothing");
    let picked = json!({"v":1,"requestId":"5c","type":"propose","maxHeight":360,"candidate":{"url":"https://example.invalid/a.m3u8","kind":"hls"}});
    let id = b.ask(picked).await["id"].as_str().expect("accepted").to_string();
    let saved: Option<u64> = Store::open(&dir.path().join("a.db")).unwrap().setting(&format!("height.{id}")).unwrap();
    assert_eq!(saved, Some(360), "the picked quality is kept for this download");
    s.remove(id.parse().unwrap()).await.unwrap();
    assert!(s.list().unwrap().is_empty());

    let describe = |id: &str, url: &str| json!({"v":1,"requestId":id,"type":"describe","pageUrl":url});
    // Neither page is a video, so no website is asked.
    let r = b.ask(describe("5d", "https://www.youtube.com/feed/history")).await;
    assert_eq!((&r["type"], &r["site"]["name"], &r["site"]["drm"]), (&json!("site"), &json!("YouTube"), &json!(false)));
    assert!(r["site"]["official"]["url"].as_str().unwrap().starts_with("https://studio.youtube.com"));
    assert_eq!(b.ask(describe("5e", "https://example.com/a")).await["site"], json!(null));
    let r = b.ask(propose("5f", "https://video.twimg.com/ext_tw_video/1/a.mp4")).await;
    assert_eq!(r["verdict"]["reason"], "site_not_authorised");

    s.set_settings(udm_service::Settings { max_active: 1, ..Default::default() }).unwrap();
    let r = b.ask(propose("6", "https://example.invalid/a.zip")).await;
    assert_eq!(r["type"], "accepted");
    assert_eq!(b.ask(propose("6", "https://example.invalid/a.zip")).await["id"], r["id"], "a repeat adds nothing");
    assert_eq!(s.list().unwrap().len(), 1);
    assert_eq!(b.ask(json!({"v":1,"requestId":"7","type":"status","id":r["id"]})).await["type"], "status");
    let other = udm_core::DownloadId::new();
    assert_eq!(b.ask(json!({"v":1,"requestId":"8","type":"status","id":other})).await["code"], "bad_request");
    assert_eq!(b.ask(json!({"v":3,"requestId":"9","type":"hello"})).await["code"], "version_mismatch");
    assert_eq!(b.ask(json!({"v":1,"requestId":"10","type":"delete_everything"})).await["code"], "bad_request");

    // Version 2. An older extension keeps getting version 1 answers.
    let two = |id: &str, mut m: Value| {
        m["v"] = json!(2);
        m["requestId"] = json!(id);
        m
    };
    let clip = json!({"url":"https://example.invalid/film/a.m3u8?Expires=1&Signature=x","kind":"hls","title":"My: film","pageOrigin":"https://example.invalid/private"});
    let film = |pick: Value| json!({"type":"propose","candidate":clip,"pick":pick});
    let r = b.ask(two("20", film(json!({"video":"v0-720-9"})))).await;
    assert_eq!((&r["v"], &r["type"]), (&json!(2), &json!("accepted")));
    let id: udm_core::DownloadId = r["id"].as_str().unwrap().parse().unwrap();
    let saved = s.store().get(id).unwrap().unwrap();
    assert_eq!((saved.name.as_str(), saved.page_origin.as_deref()), ("My_ film.mp4", Some("https://example.invalid")));
    let mut again = film(json!({"video":"v0-720-9"}));
    again["candidate"]["url"] = json!("https://example.invalid/film/a.m3u8?Expires=2&Signature=y");
    let r = b.ask(two("21", again.clone())).await;
    assert_eq!((&r["type"], &r["id"], &r["finished"]), (&json!("duplicate"), &json!(id), &json!(false)));
    again["again"] = json!(true);
    assert_eq!(b.ask(two("22", again)).await["type"], "accepted", "the user may want it twice");
    assert_eq!(b.ask(two("23", film(json!({"video":"v1-360-3"})))).await["type"], "accepted", "another quality");
    for bad in [json!({"video":"x".repeat(101)}), json!({"path":"/etc/passwd"}), json!("best")] {
        assert_eq!(b.ask(two("24", film(bad))).await["code"], "bad_request");
    }
    let status = |id: &udm_core::DownloadId| json!({"type":"status","id":id});
    let r = b.ask(two("24a", status(&id))).await;
    assert_eq!((&r["type"], &r["name"]), (&json!("status"), &json!("My_ film.mp4")));
    let mut later = Browserish::start(dir.path());
    assert_eq!(later.ask(two("24b", status(&id))).await["type"], "status", "also after a new connection");
    let renew = |id: &str, url: &str| json!({"type":"renew","id":id,"url":url});
    let text = id.to_string();
    for (n, url, used) in [
        ("25", "https://example.invalid/film/b.m3u8?Expires=3", false),
        ("26", "http://127.0.0.1/film/a.m3u8", false),
        ("27", "https://example.invalid/film/a.m3u8?Expires=3&Signature=z", true),
    ] {
        assert_eq!(b.ask(two(n, renew(&text, url))).await["used"], used, "{url}");
    }
    let mut own = link_to("https://example.com/own.zip");
    own.kind = udm_core::DownloadKind::File;
    let Ok(udm_service::Added::Accepted { id: own }) = s.add(own, Default::default()) else { panic!() };
    let r = b.ask(two("28", renew(&own.to_string(), "https://example.com/own.zip?Expires=1"))).await;
    assert_eq!(r["used"], false, "downloads that the user added in the app are not the extension's");
    assert_eq!(b.ask(two("28a", status(&own))).await["code"], "bad_request", "nor can it look at them");
    let options = |url: &str| json!({"type":"options","candidate":{"url":url,"kind":"hls"}});
    assert_eq!(b.ask(two("29", options("http://127.0.0.1:9/a.m3u8"))).await["verdict"]["reason"], "private_address");
    assert_eq!(b.ask(two("30", options("https://example.invalid/a.m3u8"))).await["code"], "unreachable");

    s.store().revoke_client("chromium", ID).unwrap();
    assert_eq!(b.ask(propose("11", "https://example.com/b.zip")).await["code"], "not_approved");
}

#[tokio::test]
async fn the_browser_keeps_a_download_the_app_cannot_get() {
    let dir = tempfile::tempdir().unwrap();
    let (s, _link) = app(dir.path());
    s.store().approve_client("chromium", ID).unwrap();
    let mut b = Browserish::start(dir.path());
    let mut p = propose("1", "https://example.invalid/a.zip");
    p["takeOver"] = json!({"totalBytes": 10});
    assert_eq!(b.ask(p).await["code"], "cannot_take_over");
    assert!(s.list().unwrap().is_empty());
}

#[tokio::test]
async fn bad_frames_end_only_that_connection_and_the_socket_is_private() {
    let dir = tempfile::tempdir().unwrap();
    let (s, _link) = app(dir.path());
    let path = dir.path().join("link.sock");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }
    assert!(Link::start(s, &path).is_err(), "a second app cannot take the socket");
    let mut raw = transport::connect(&path).await.unwrap();
    raw.write_all(&u32::MAX.to_ne_bytes()).await.unwrap();
    assert!(read_frame(&mut raw).await.ok().flatten().is_none());
    let mut b = Browserish::start(dir.path());
    assert_eq!(b.ask(json!({"v":1,"requestId":"1","type":"hello"})).await["type"], "ready");
}

fn place(home: &Path) -> Place {
    // On Windows this is a test key, removed again below.
    Place { home: home.into(), registry: r"Software\org.udm.test".into() }
}

#[cfg(windows)]
#[tokio::test]
async fn many_extensions_can_connect_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let (_s, _link) = app(dir.path());
    let mut all: Vec<_> = (0..8).map(|_| Browserish::start(dir.path())).collect();
    for b in &mut all {
        assert_eq!(b.ask(json!({"v":1,"requestId":"1","type":"hello"})).await["type"], "ready");
    }
}

#[test]
fn browser_registration_names_only_our_extension() {
    let home = tempfile::tempdir().unwrap();
    let place = place(home.path());
    let host = home.path().join("udm-host");
    assert!(register::connect(Browser::Chrome, &place, &host).is_err());
    std::fs::write(&host, "").unwrap();
    for b in Browser::ALL {
        assert!(!b.is_connected(&place, &host));
        let p = register::connect(b, &place, &host).unwrap();
        let v: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
        let allowed = if b == Browser::Firefox { &v["allowed_extensions"] } else { &v["allowed_origins"] };
        assert_eq!(allowed.as_array().unwrap().len(), 1);
        assert!(b.is_connected(&place, &host));
        register::disconnect(b, &place).unwrap();
        assert!(!b.is_connected(&place, &host));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn brave_on_a_mac_uses_the_folder_it_really_reads() {
    let home = tempfile::tempdir().unwrap();
    let place = place(home.path());
    let host = home.path().join("udm-host");
    std::fs::write(&host, "").unwrap();
    let p = register::connect(Browser::Brave, &place, &host).unwrap();
    assert!(p.ends_with("Google/Chrome/NativeMessagingHosts/org.udm.host.json"));
    assert!(Browser::Chrome.is_connected(&place, &host));
    register::disconnect(Browser::Chrome, &place).unwrap();
    assert!(!Browser::Brave.is_connected(&place, &host));
}

fn link_to(url: &str) -> udm_core::policy::Candidate {
    serde_json::from_value(json!({"url":url,"kind":"file"})).unwrap()
}
