use std::{path::Path, time::Duration};
use udm_core::{
    DownloadId, DownloadKind, DownloadState,
    policy::{Candidate, Reason},
};
use udm_engine::Tuning;
use udm_service::*;
use udm_testserver::{Resource, TestServer, sample};

fn tuning() -> Tuning {
    Tuning {
        min_part: 64 * 1024,
        first_wait: Duration::from_millis(5),
        retries: 2,
        sync_every: Duration::from_millis(50),
        ..Default::default()
    }
}
fn open(dir: &Path) -> Service {
    Service::start(Store::open(&dir.join("app.db")).unwrap(), &dir.join("Downloads"), tuning()).unwrap()
}
fn link(url: &str) -> Candidate {
    Candidate {
        url: url.into(),
        kind: DownloadKind::File,
        page_origin: None,
        suggested_name: None,
        title: None,
        encrypted_media_seen: false,
    }
}
fn local() -> AddOptions {
    AddOptions { private_address_confirmed: true, allow_duplicate: true, ..Default::default() }
}
fn add(s: &Service, url: &str, o: AddOptions) -> DownloadId {
    match s.add(link(url), o).unwrap() {
        Added::Accepted { id } => id,
        a => panic!("{a:?}"),
    }
}
async fn until(s: &Service, id: DownloadId, want: impl Fn(&View) -> bool) -> View {
    let mut events = s.events();
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let v = s.get(id).unwrap();
            if want(&v) {
                return v;
            }
            let _ = tokio::time::timeout(Duration::from_millis(50), events.recv()).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("still {:?}", s.get(id)))
}
async fn until_state(s: &Service, id: DownloadId, want: DownloadState) -> View {
    until(s, id, |v| v.state == want).await
}
fn slow(body: Vec<u8>) -> Resource {
    let mut r = Resource::new(body);
    r.block_delay = Duration::from_millis(8);
    r
}

#[tokio::test]
async fn downloads_names_and_lists_a_file() {
    let (dir, web) = (tempfile::tempdir().unwrap(), TestServer::start().await);
    let body = sample(500_000, 1);
    let mut r = Resource::new(body.clone());
    r.extra_headers = vec![("Content-Disposition".into(), "attachment; filename=\"../../real name.zip\"".into())];
    web.put("/get", r);
    let s = open(dir.path());
    s.store()
        .set_category_rules(&[CategoryRule {
            category: "Archives".into(),
            destination_id: None,
            field: "extension".into(),
            pattern: "zip".into(),
        }])
        .unwrap();
    let first = until_state(&s, add(&s, &web.url("/get"), local()), DownloadState::Completed).await;
    assert_eq!(first.name, "real name.zip");
    assert!(std::fs::read(&first.path).unwrap() == body);
    let second = until_state(&s, add(&s, &web.url("/get"), local()), DownloadState::Completed).await;
    assert_eq!(second.name, "real name (1).zip");
    let mine = until_state(
        &s,
        add(&s, &web.url("/get"), AddOptions { name: Some("mine.zip".into()), ..local() }),
        DownloadState::Completed,
    )
    .await;
    assert_eq!(mine.name, "mine.zip");

    let lib = s.library("").unwrap();
    assert_eq!((lib.len(), lib[0].media_kind.as_str(), lib[0].category.as_deref()), (3, "archive", Some("Archives")));
    std::fs::remove_file(&first.path).unwrap();
    assert_eq!(s.library("").unwrap().iter().filter(|i| i.missing).count(), 1);
    s.remove(second.id).await.unwrap();
    assert!(Path::new(&second.path).exists(), "removing from the list keeps the file");
    let leftovers = std::fs::read_dir(dir.path().join("Downloads"))
        .unwrap()
        .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().ends_with("udmpart"))
        .count();
    assert_eq!(leftovers, 0);
}

#[tokio::test]
async fn pause_restart_and_resume_keep_progress() {
    let (dir, web) = (tempfile::tempdir().unwrap(), TestServer::start().await);
    let body = sample(3_000_000, 2);
    web.put("/a.bin", slow(body.clone()));
    let s = open(dir.path());
    let id = add(&s, &web.url("/a.bin"), local());
    until(&s, id, |v| v.received > 500_000).await;
    s.pause(id).await.unwrap();
    let paused = s.get(id).unwrap();
    assert_eq!(paused.state, DownloadState::Paused);
    s.resume(id).unwrap();
    until(&s, id, |v| v.state == DownloadState::Running && v.received > paused.received).await;
    s.shutdown().await; // closing the app
    let before = s.get(id).unwrap();
    assert_eq!(before.state, DownloadState::Queued);
    drop(s);

    web.clear_seen();
    let s = open(dir.path());
    let v = until_state(&s, id, DownloadState::Completed).await;
    assert!(std::fs::read(v.path).unwrap() == body);
    assert!(web.seen().iter().all(|r| r.headers.contains_key("if-range")), "nothing started from zero");
}

#[tokio::test]
async fn refuses_before_any_request_is_sent() {
    let (dir, web) = (tempfile::tempdir().unwrap(), TestServer::start().await);
    let s = open(dir.path());
    let reason = |c: Candidate, o: AddOptions| match s.add(c, o).unwrap() {
        Added::NotAllowed { verdict } => verdict.reason,
        a => panic!("{a:?}"),
    };
    assert_eq!(reason(link(&web.url("/a.bin")), AddOptions::default()), Reason::PrivateAddress);
    let drm = Candidate { encrypted_media_seen: true, ..link("https://example.com/film.mp4") };
    assert_eq!(reason(drm, AddOptions::default()), Reason::DrmProtected);
    s.set_settings(Settings { blocked_hosts: vec![" Example.com ".into()], ..s.settings() }).unwrap();
    assert_eq!(reason(link("https://www.example.com/a"), AddOptions::default()), Reason::SiteNotPermitted);
    assert!(web.seen().is_empty() && s.list().unwrap().is_empty());
}

#[tokio::test]
async fn the_queue_respects_its_limit_and_one_request_is_one_download() {
    let (dir, web) = (tempfile::tempdir().unwrap(), TestServer::start().await);
    let s = open(dir.path());
    s.set_settings(Settings { max_active: 2, connections: 1, ..Default::default() }).unwrap();
    let ids: Vec<_> = (0..5)
        .map(|i| {
            web.put(&format!("/{i}.bin"), slow(sample(200_000, i + 1)));
            add(&s, &web.url(&format!("/{i}.bin")), AddOptions { request_key: Some(i.to_string()), ..local() })
        })
        .collect();
    assert_eq!(add(&s, &web.url("/0.bin"), AddOptions { request_key: Some("0".into()), ..local() }), ids[0]);
    let mut events = s.events();
    let most = tokio::time::timeout(Duration::from_secs(20), async {
        let mut most = 0;
        loop {
            let all = s.list().unwrap();
            assert_eq!(all.len(), 5);
            let running =
                all.iter().filter(|v| matches!(v.state, DownloadState::Running | DownloadState::Processing)).count();
            assert!(running <= 2, "{running} downloads ran together");
            most = most.max(running);
            if all.iter().all(|v| v.state == DownloadState::Completed) {
                return most;
            }
            let _ = tokio::time::timeout(Duration::from_millis(5), events.recv()).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(most, 2, "both places were used");
}

#[tokio::test]
async fn failures_explain_themselves_and_a_new_link_continues() {
    let (dir, web) = (tempfile::tempdir().unwrap(), TestServer::start().await);
    let body = sample(2_000_000, 9);
    web.put("/old.bin", slow(body.clone()));
    let s = open(dir.path());
    let id = add(&s, &web.url("/old.bin"), local());
    until(&s, id, |v| v.received > 400_000).await;
    s.pause(id).await.unwrap();
    let mut gone = Resource::new(vec![]);
    gone.fixed_status = Some(410);
    web.put("/old.bin", gone);
    s.resume(id).unwrap();
    let v = until_state(&s, id, DownloadState::Failed).await;
    assert_eq!(v.error_code.as_deref(), Some("expired_link"));
    assert!(v.received > 0, "progress is kept");
    web.put("/new.bin", Resource::new(body.clone()));
    web.clear_seen();
    assert!(matches!(s.replace_link(id, &web.url("/new.bin"), true).unwrap(), Added::Accepted { .. }));
    let v = until_state(&s, id, DownloadState::Completed).await;
    assert!(std::fs::read(v.path).unwrap() == body);
    assert!(web.seen().iter().all(|r| r.headers.contains_key("if-range")));
}

#[tokio::test]
async fn cancel_deletes_unfinished_data_and_closed_schedules_wait() {
    let (dir, web) = (tempfile::tempdir().unwrap(), TestServer::start().await);
    web.put("/a.bin", slow(sample(3_000_000, 3)));
    let s = open(dir.path());
    let id = add(&s, &web.url("/a.bin"), local());
    until(&s, id, |v| v.received > 0).await;
    s.cancel(id).await.unwrap();
    assert_eq!(std::fs::read_dir(dir.path().join("Downloads")).unwrap().count(), 0);
    assert_eq!(s.get(id).unwrap().received, 0);
    assert!(matches!(s.pause(id).await, Err(ServiceError::WrongState)));

    let mut never = Schedule {
        id: 0,
        name: "Off".into(),
        days_mask: 127,
        start_minute: 0,
        end_minute: 0,
        speed_limit_bps: None,
        enabled: false,
    };
    never.id = s.save_schedule(&never).unwrap();
    web.put("/b.bin", Resource::new(sample(1000, 3)));
    let b = add(&s, &web.url("/b.bin"), AddOptions { schedule_id: Some(never.id), ..local() });
    let c = add(&s, &web.url("/b.bin"), local());
    until_state(&s, c, DownloadState::Completed).await;
    assert_eq!(s.get(b).unwrap().state, DownloadState::Queued, "waits for its schedule");
    never.enabled = true;
    s.save_schedule(&never).unwrap();
    until_state(&s, b, DownloadState::Completed).await;
}

#[tokio::test]
async fn site_rules_change_links_but_never_skip_the_policy() {
    let dir = tempfile::tempdir().unwrap();
    let s = open(dir.path());
    let pack = |version: u32, to: &str, key: u8| {
        let p = format!(
            r#"{{"id":"t","version":{version},"name":"T","rules":[{{"match":"https://page.example.com/view/{{f*}}","to":"{to}"}}]}}"#
        );
        udm_rules::sign(&p, &[key; 32]).unwrap()
    };
    let first = pack(1, "https://files.example.com/{f}", 1);
    assert_eq!(s.inspect_rules(&first).unwrap().sites, ["files.example.com", "page.example.com"]);
    assert!(s.rules().unwrap().is_empty(), "looking does not install");
    s.install_rules(&first).unwrap();
    assert!(
        s.install_rules(&pack(2, "https://files.example.com/{f}", 9)).is_err(),
        "another publisher cannot update it"
    );
    let paused = || AddOptions { start_paused: true, ..Default::default() };
    let id = add(&s, "https://page.example.com/view/a/b.zip", paused());
    assert_eq!(s.get(id).unwrap().site, "files.example.com");
    s.set_settings(Settings { blocked_hosts: vec!["files.example.com".into()], ..s.settings() }).unwrap();
    assert!(matches!(s.add(link("https://page.example.com/view/b.zip"), paused()).unwrap(), Added::NotAllowed { .. }));
    s.store().enable_rules("t", false).unwrap();
    let id = add(&s, "https://page.example.com/view/b.zip", paused());
    assert_eq!(s.get(id).unwrap().site, "page.example.com");
    s.store().remove_rules("t").unwrap();
    assert!(s.rules().unwrap().is_empty());
}

#[tokio::test]
async fn the_assistant_sends_only_what_is_allowed() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use udm_assist::{DataClass, ProviderKind};
    use udm_service::assistant::{Help, NewProvider};
    let dir = tempfile::tempdir().unwrap();
    let s = open(dir.path());
    assert_eq!(s.suggest_name("a.pdf").await.unwrap(), Help::Off);
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = Some(format!("http://{}", l.local_addr().unwrap()));
    let (tx, mut got) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        loop {
            let (mut c, _) = l.accept().await.unwrap();
            let (mut text, mut b) = (String::new(), [0; 4096]);
            while !text.ends_with('}') {
                let n = c.read(&mut b).await.unwrap();
                text += std::str::from_utf8(&b[..n]).unwrap();
            }
            tx.send(text).unwrap();
            let body = r#"{"message":{"content":"setup.exe"}}"#;
            c.write_all(
                format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len())
                    .as_bytes(),
            )
            .await
            .unwrap();
        }
    });
    s.set_provider(NewProvider { kind: ProviderKind::Local, model: "m".into(), endpoint, api_key: None }).unwrap();
    assert_eq!(s.suggest_name("a.pdf").await.unwrap(), Help::ConsentRequired { missing: DataClass::Filename });
    assert!(got.try_recv().is_err(), "nothing was sent");
    s.allow_data(DataClass::Filename, true).unwrap();
    assert!(matches!(s.suggest_name("a.pdf").await.unwrap(), Help::Failed { .. }), "a new extension is not accepted");
    assert!(got.recv().await.unwrap().contains("a.pdf"));

    let id = add(&s, "https://secret-site.invalid/x.zip?token=abc", AddOptions::default());
    until_state(&s, id, DownloadState::Failed).await;
    s.allow_data(DataClass::ErrorCode, true).unwrap();
    assert!(matches!(s.explain_failure(id).await.unwrap(), Help::Ok { .. }));
    let sent = got.recv().await.unwrap();
    assert!(sent.contains("error_code: network") && !sent.contains("secret-site") && !sent.contains("token"));
    s.remove_provider().unwrap();
    assert_eq!(s.explain_failure(id).await.unwrap(), Help::Off);
}
