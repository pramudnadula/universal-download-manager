//! A small HTTP server for tests. It can misbehave on purpose, so the engine is
//! tested against real sockets instead of mock objects.

use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

#[derive(Clone)]
pub struct Resource {
    pub body: Arc<Vec<u8>>,
    pub etag: Option<String>,
    pub ranges: bool,
    pub send_length: bool,
    pub content_type: String,
    pub extra_headers: Vec<(String, String)>,
    /// Close the connection after this many body bytes, for the first `cut_times` responses.
    pub cut_after: Option<usize>,
    pub cut_times: usize,
    /// Answer this status for the first `fail_times` requests.
    pub fail_status: u16,
    pub fail_times: usize,
    /// Always answer with this status and no body.
    pub fixed_status: Option<u16>,
    /// Ignore the range that was asked for and send a different one.
    pub wrong_range: bool,
    /// Wait between 16 KiB blocks.
    pub block_delay: Duration,
    /// Answer 503 when more than this many requests are open.
    pub max_parallel: usize,
}

impl Resource {
    pub fn new(body: Vec<u8>) -> Self {
        Self {
            body: Arc::new(body),
            etag: Some("\"v1\"".into()),
            ranges: true,
            send_length: true,
            content_type: "application/octet-stream".into(),
            extra_headers: vec![],
            cut_after: None,
            cut_times: 0,
            fail_status: 503,
            fail_times: 0,
            fixed_status: None,
            wrong_range: false,
            block_delay: Duration::ZERO,
            max_parallel: usize::MAX,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Seen {
    pub path: String,
    pub headers: HashMap<String, String>,
}

pub struct TestServer {
    pub addr: SocketAddr,
    state: Arc<State>,
    task: tokio::task::JoinHandle<()>,
}

#[derive(Default)]
struct State {
    resources: Mutex<HashMap<String, Resource>>,
    seen: Mutex<Vec<Seen>>,
    open: AtomicUsize,
    peak: AtomicUsize,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl TestServer {
    pub async fn start() -> Self {
        Self::start_on(0).await
    }
    pub async fn start_on(port: u16) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", port)).await.expect("bind test server");
        let addr = listener.local_addr().expect("address");
        let state = Arc::new(State::default());
        let shared = state.clone();
        let task = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let state = shared.clone();
                tokio::spawn(async move {
                    let _ = serve(socket, state).await;
                });
            }
        });
        Self { addr, state, task }
    }
    pub fn put(&self, path: &str, r: Resource) {
        self.state.resources.lock().unwrap().insert(path.into(), r);
    }
    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }
    pub fn seen(&self) -> Vec<Seen> {
        self.state.seen.lock().unwrap().clone()
    }
    pub fn clear_seen(&self) {
        self.state.seen.lock().unwrap().clear();
    }
    pub fn peak_parallel(&self) -> usize {
        self.state.peak.load(Ordering::SeqCst)
    }
}

struct OpenGuard(Arc<State>);
impl Drop for OpenGuard {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Ordering::SeqCst);
    }
}

async fn serve(mut socket: TcpStream, state: Arc<State>) -> std::io::Result<()> {
    let mut head = Vec::new();
    let mut buf = [0u8; 2048];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = socket.read(&mut buf).await?;
        if n == 0 || head.len() > 64 * 1024 {
            return Ok(());
        }
        head.extend_from_slice(&buf[..n]);
    }
    let head = String::from_utf8_lossy(&head).to_string();
    let mut lines = head.split("\r\n");
    let target = lines.next().unwrap_or_default().split(' ').nth(1).unwrap_or("/").to_string();
    let path = target.split('?').next().unwrap_or("/").to_string();
    let headers: HashMap<String, String> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    state.seen.lock().unwrap().push(Seen { path: target, headers: headers.clone() });

    let open = state.open.fetch_add(1, Ordering::SeqCst) + 1;
    let _guard = OpenGuard(state.clone());
    state.peak.fetch_max(open, Ordering::SeqCst);

    let plan = {
        let mut all = state.resources.lock().unwrap();
        all.get_mut(&path).map(|r| {
            let snapshot = r.clone();
            if r.fail_times > 0 {
                r.fail_times -= 1;
            } else if r.cut_times > 0 {
                r.cut_times -= 1;
            }
            snapshot
        })
    };
    let Some(r) = plan else { return status(&mut socket, 404, &[]).await };
    if r.fail_times > 0 {
        return status(&mut socket, r.fail_status, &r.extra_headers).await;
    }
    if open > r.max_parallel {
        return status(&mut socket, 503, &[]).await;
    }
    if let Some(code) = r.fixed_status {
        return status(&mut socket, code, &r.extra_headers).await;
    }

    let size = r.body.len();
    let range = headers
        .get("range")
        .and_then(|v| parse_range(v, size))
        .filter(|_| r.ranges && headers.get("if-range").is_none_or(|v| Some(v) == r.etag.as_ref()));
    let (code, mut from, mut to) = match range {
        Some((a, b)) => (206, a, b),
        None => (200, 0, size),
    };
    if code == 206 && from >= size {
        return status(&mut socket, 416, &[("Content-Range".into(), format!("bytes */{size}"))]).await;
    }
    if code == 206 && r.wrong_range && to - from > 1 {
        (from, to) = (0, to - from);
    }
    let mut out = format!("HTTP/1.1 {code} X\r\nConnection: close\r\nContent-Type: {}\r\n", r.content_type);
    if r.send_length {
        out += &format!("Content-Length: {}\r\n", to - from);
    }
    if r.ranges {
        out += "Accept-Ranges: bytes\r\n";
    }
    if code == 206 {
        out += &format!("Content-Range: bytes {from}-{}/{size}\r\n", to - 1);
    }
    if let Some(e) = &r.etag {
        out += &format!("ETag: {e}\r\n");
    }
    for (k, v) in &r.extra_headers {
        out += &format!("{k}: {v}\r\n");
    }
    out += "\r\n";
    socket.write_all(out.as_bytes()).await?;

    // The one-byte check request is never cut.
    let cut = r.cut_after.filter(|_| r.cut_times > 0 && to - from > 1).unwrap_or(usize::MAX);
    let body = &r.body[from..to.min(from.saturating_add(cut))];
    for block in body.chunks(16 * 1024) {
        socket.write_all(block).await?;
        if !r.block_delay.is_zero() {
            tokio::time::sleep(r.block_delay).await;
        }
    }
    socket.shutdown().await
}

fn parse_range(v: &str, size: usize) -> Option<(usize, usize)> {
    let (a, b) = v.strip_prefix("bytes=")?.split_once('-')?;
    let a: usize = a.parse().ok()?;
    let b = if b.is_empty() { size } else { (b.parse::<usize>().ok()? + 1).min(size) };
    Some((a, b))
}

async fn status(s: &mut TcpStream, code: u16, headers: &[(String, String)]) -> std::io::Result<()> {
    let mut out = format!("HTTP/1.1 {code} X\r\nConnection: close\r\nContent-Length: 0\r\n");
    for (k, v) in headers {
        out += &format!("{k}: {v}\r\n");
    }
    s.write_all((out + "\r\n").as_bytes()).await?;
    s.shutdown().await
}

/// Repeatable bytes in which every position differs from its neighbours.
pub fn sample(len: usize, seed: u64) -> Vec<u8> {
    let mut x = seed | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect()
}
