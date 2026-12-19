use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;
use udm_core::{
    DownloadId, DownloadKind, Part,
    policy::{self, ApprovedJob, Candidate, PolicyContext},
};
use udm_engine::*;
use udm_testserver::{Resource, TestServer, sample};

#[derive(Default)]
struct Log {
    meta: Mutex<Option<Meta>>,
    parts: Mutex<Vec<Part>>,
    plans: Mutex<u32>,
    received: Mutex<usize>,
    stop_after: Mutex<Option<(usize, CancellationToken)>>,
}
impl Observer for Log {
    fn planned(&self, m: &Meta, p: &[Part]) -> Result<(), String> {
        *self.meta.lock().unwrap() = Some(m.clone());
        *self.parts.lock().unwrap() = p.to_vec();
        *self.plans.lock().unwrap() += 1;
        Ok(())
    }
    fn durable(&self, i: u32, d: u64) -> Result<(), String> {
        self.parts.lock().unwrap()[i as usize].durable = d;
        Ok(())
    }
    fn received(&self, n: usize) {
        let mut r = self.received.lock().unwrap();
        *r += n;
        if let Some((limit, t)) = &*self.stop_after.lock().unwrap()
            && *r >= *limit
        {
            t.cancel()
        }
    }
}
impl Log {
    fn saved(&self) -> Option<Saved> {
        let m = self.meta.lock().unwrap().clone()?;
        Some(Saved { validator: m.validator?, total: m.total?, parts: self.parts.lock().unwrap().clone() })
    }
}

fn job(url: &str, private: bool) -> ApprovedJob {
    let c = Candidate {
        url: url.into(),
        kind: DownloadKind::File,
        page_origin: None,
        suggested_name: None,
        title: None,
        encrypted_media_seen: false,
    };
    policy::approve(DownloadId::new(), &c, &PolicyContext { private_address_confirmed: private, ..Default::default() })
        .unwrap()
}
fn engine(rate: u64) -> HttpEngine {
    HttpEngine::new(
        Arc::new(Limiter::new(rate)),
        Tuning {
            min_part: 64 * 1024,
            first_wait: Duration::from_millis(5),
            longest_wait: Duration::from_secs(2),
            ..Default::default()
        },
    )
    .unwrap()
}
struct Case {
    server: TestServer,
    dir: tempfile::TempDir,
    log: Arc<Log>,
}
impl Case {
    async fn new(r: Resource) -> Self {
        let server = TestServer::start().await;
        server.put("/file.bin", r);
        Self { server, dir: tempfile::tempdir().unwrap(), log: Arc::default() }
    }
    fn part(&self) -> PathBuf {
        self.dir.path().join("x.udmpart")
    }
    async fn run_with(&self, saved: Option<Saved>, stop: CancellationToken, rate: u64) -> Result<(), EngineError> {
        let req = Request {
            job: job(&self.server.url("/file.bin"), true),
            part_file: self.part(),
            saved,
            connections: 4,
            stop,
        };
        tokio::time::timeout(Duration::from_secs(30), engine(rate).run(req, self.log.clone()))
            .await
            .expect("finished in time")
    }
    async fn run(&self) -> Result<(), EngineError> {
        self.run_with(None, CancellationToken::new(), 0).await
    }
    async fn pause_after(&self, bytes: usize) -> Saved {
        let stop = CancellationToken::new();
        *self.log.stop_after.lock().unwrap() = Some((bytes, stop.clone()));
        assert!(matches!(self.run_with(None, stop, 0).await, Err(EngineError::Stopped)));
        *self.log.stop_after.lock().unwrap() = None;
        self.log.saved().unwrap()
    }
    fn bytes(&self) -> Vec<u8> {
        std::fs::read(self.part()).unwrap()
    }
}

#[tokio::test]
async fn several_connections_rebuild_the_exact_file() {
    let body = sample(3_000_001, 7);
    let mut r = Resource::new(body.clone());
    r.block_delay = Duration::from_millis(1);
    let c = Case::new(r).await;
    c.run().await.unwrap();
    assert!(c.bytes() == body);
    assert!(c.server.peak_parallel() >= 2, "used several connections");
    assert!(c.log.parts.lock().unwrap().iter().all(Part::is_complete));
}

#[tokio::test]
async fn works_without_ranges_length_or_validator() {
    for (ranges, length, etag) in [(false, true, true), (false, false, false), (true, true, false)] {
        let body = sample(400_000, 3);
        let mut r = Resource::new(body.clone());
        (r.ranges, r.send_length) = (ranges, length);
        if !etag {
            r.etag = None
        }
        let c = Case::new(r).await;
        c.run().await.unwrap();
        assert!(c.bytes() == body, "{ranges} {length} {etag}");
        assert_eq!(c.server.peak_parallel(), 1);
        if !ranges {
            assert_eq!(c.server.seen().len(), 1, "a one-time link is asked only once")
        }
    }
}

#[tokio::test]
async fn empty_file() {
    let c = Case::new(Resource::new(vec![])).await;
    c.run().await.unwrap();
    assert!(c.bytes().is_empty());
}

#[tokio::test]
async fn continues_after_dropped_connections() {
    for ranges in [true, false] {
        let body = sample(900_000, 11);
        let mut r = Resource::new(body.clone());
        (r.cut_after, r.cut_times, r.ranges) = (Some(30_000), 4, ranges);
        let c = Case::new(r).await;
        c.run().await.unwrap();
        assert!(c.bytes() == body);
    }
}

#[tokio::test]
async fn pause_then_resume_fetches_only_what_is_missing() {
    let body = sample(3_000_000, 5);
    let mut r = Resource::new(body.clone());
    r.block_delay = Duration::from_millis(1);
    let c = Case::new(r).await;
    let saved = c.pause_after(1_000_000).await;
    let durable: u64 = saved.parts.iter().map(|p| p.durable).sum();
    assert!(durable >= 900_000, "progress was saved: {durable}");
    *c.log.received.lock().unwrap() = 0;
    c.server.clear_seen();
    c.run_with(Some(saved), CancellationToken::new(), 0).await.unwrap();
    assert!(c.bytes() == body);
    assert_eq!(*c.log.received.lock().unwrap() as u64, 3_000_000 - durable);
    assert!(c.server.seen().iter().all(|s| s.headers.get("if-range").map(String::as_str) == Some("\"v1\"")));
}

#[tokio::test]
async fn a_changed_file_is_never_mixed_with_old_bytes() {
    let mut r = Resource::new(sample(2_000_000, 1));
    r.block_delay = Duration::from_millis(1);
    let c = Case::new(r).await;
    let saved = c.pause_after(600_000).await;
    let new = sample(2_000_000, 99); // same size, different content
    let mut r = Resource::new(new.clone());
    r.etag = Some("\"v2\"".into());
    c.server.put("/file.bin", r);
    c.run_with(Some(saved), CancellationToken::new(), 0).await.unwrap();
    assert!(c.bytes() == new);
    assert_eq!(*c.log.plans.lock().unwrap(), 2);
}

#[tokio::test]
async fn a_damaged_partial_file_is_downloaded_again() {
    let body = sample(1_500_000, 4);
    let mut r = Resource::new(body.clone());
    r.block_delay = Duration::from_millis(1);
    let c = Case::new(r).await;
    let saved = c.pause_after(500_000).await;
    std::fs::write(c.part(), b"short").unwrap();
    c.run_with(Some(saved), CancellationToken::new(), 0).await.unwrap();
    assert!(c.bytes() == body);
}

#[tokio::test]
async fn busy_sites_get_fewer_connections() {
    let body = sample(1_200_000, 8);
    let mut r = Resource::new(body.clone());
    (r.max_parallel, r.block_delay) = (1, Duration::from_millis(1));
    let c = Case::new(r).await;
    c.run().await.unwrap();
    assert!(c.bytes() == body);

    let mut r = Resource::new(body.clone());
    r.fail_times = 3;
    let c = Case::new(r).await;
    c.run().await.unwrap();
    assert!(c.bytes() == body);
}

#[tokio::test]
async fn wrong_ranges_and_error_pages_are_rejected() {
    let mut r = Resource::new(sample(500_000, 2));
    r.wrong_range = true;
    assert!(matches!(Case::new(r).await.run().await, Err(EngineError::BadRange)));

    for (code, want) in [
        (401, "login_or_paywall"),
        (403, "forbidden"),
        (404, "expired_link"),
        (410, "expired_link"),
        (400, "http_error"),
    ] {
        let mut r = Resource::new(vec![]);
        r.fixed_status = Some(code);
        assert_eq!(Case::new(r).await.run().await.unwrap_err().code(), want);
    }

    let c = Case::new(Resource::new(vec![])).await;
    let mut page = Resource::new(b"<html>sign in</html>".to_vec());
    page.content_type = "text/html; charset=utf-8".into();
    // Links to a page often have no file ending, such as a video site's /watch/1.
    for (path, saved) in [("/movie.mp4", false), ("/watch/1", false), ("/", false), ("/manual.html", true)] {
        c.server.put(path, page.clone());
        let req = Request {
            job: job(&c.server.url(path), true),
            part_file: c.part(),
            saved: None,
            connections: 1,
            stop: CancellationToken::new(),
        };
        let got = engine(0).run(req, c.log.clone()).await;
        assert!(if saved { got.is_ok() } else { matches!(got, Err(EngineError::UnexpectedPage)) }, "{path}");
    }
}

#[tokio::test]
async fn a_long_retry_after_is_reported_instead_of_ignored() {
    let mut r = Resource::new(vec![1]);
    r.fixed_status = Some(429);
    r.extra_headers = vec![("Retry-After".into(), "3600".into())];
    let e = Case::new(r).await.run().await.unwrap_err();
    assert!(matches!(e, EngineError::Busy { retry_after: Some(d) } if d.as_secs() == 3600));
}

#[tokio::test]
async fn public_names_and_redirects_cannot_reach_private_addresses() {
    // localtest.me style names need the internet, so use a name that the
    // system resolves to this computer.
    let c = Case::new(Resource::new(vec![1])).await;
    let mut r = Resource::new(vec![]);
    (r.fixed_status, r.extra_headers) = (Some(302), vec![("Location".into(), "ftp://example.com/x".into())]);
    c.server.put("/file.bin", r);
    assert!(matches!(c.run().await, Err(EngineError::BadRedirect)));

    let host = String::from_utf8(std::process::Command::new("hostname").output().unwrap().stdout).unwrap();
    let host = host.trim().trim_end_matches(".local").to_string();
    if let Ok(mut found) = tokio::net::lookup_host((host.as_str(), 0)).await
        && found.all(|a| policy::is_private_ip(a.ip()))
    {
        let url = format!("http://{host}:{}/file.bin", c.server.addr.port());
        let req = Request {
            job: job(&url, false),
            part_file: c.part(),
            saved: None,
            connections: 1,
            stop: CancellationToken::new(),
        };
        assert!(matches!(engine(0).run(req, c.log.clone()).await, Err(EngineError::PrivateAddress)));
    } else {
        eprintln!("name lookup part skipped: this computer's name does not resolve to a private address");
    }
}

#[tokio::test]
async fn speed_limit_is_respected() {
    let c = Case::new(Resource::new(sample(600_000, 6))).await;
    let start = Instant::now();
    c.run_with(None, CancellationToken::new(), 400_000).await.unwrap();
    let took = start.elapsed().as_secs_f64();
    assert!((1.2..4.0).contains(&took), "took {took}");
}

#[test]
fn finishing_never_replaces_a_file() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("a.zip"), b"mine").unwrap();
    std::fs::write(d.path().join("p"), b"new").unwrap();
    let out = finish(&d.path().join("p"), d.path(), "a.zip").unwrap();
    assert_eq!(out.file_name().unwrap(), "a (1).zip");
    assert_eq!(std::fs::read(d.path().join("a.zip")).unwrap(), b"mine");
    assert_eq!(std::fs::read(out).unwrap(), b"new");
    assert!(!d.path().join("p").exists());
}

#[tokio::test]
async fn playlists_cannot_point_at_private_addresses() {
    let d = tempfile::tempdir().unwrap();
    let (e, stop) = (engine(0), CancellationToken::new());
    let public = job("https://example.com/a.m3u8", false);
    for bad in ["http://192.168.0.1/1.ts", "http://localhost/1.ts", "file:///etc/passwd"] {
        let url = bad.parse().unwrap();
        let r = e.fetch_segment(&public, &url, None, &d.path().join("1"), &stop, &|_| {}).await;
        assert!(matches!(r, Err(EngineError::PrivateAddress | EngineError::BadRedirect)), "{bad}");
        assert!(e.fetch_small(&public, &url, 10, &stop).await.is_err());
    }
}
