//! The app's own HTTP download engine.
//!
//! A file is split into parts that several connections fetch. A part's progress
//! is reported only after its bytes are on disk. Every request for a part says
//! which version of the file it expects, so versions are never mixed.

mod error;
mod finish;
mod http;
#[cfg(feature = "test-site")]
pub use http::test_site;
mod limit;

pub use error::EngineError;
pub use finish::{finish, sha256_file};
pub use http::Meta;
pub use limit::Limiter;

use futures_util::StreamExt;
use reqwest::{Client, RequestBuilder, Response, StatusCode, header};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    fs::{File, OpenOptions},
    io::{AsyncSeekExt, AsyncWriteExt, BufWriter, SeekFrom},
};
use tokio_util::sync::CancellationToken;
use udm_core::{
    DownloadKind, Part, Validator,
    policy::{ApprovedJob, is_private_host},
};
use url::Url;

/// Receives progress. Calls must be quick because they run between writes.
pub trait Observer: Send + Sync + 'static {
    /// A new plan replaces every earlier part.
    fn planned(&self, meta: &Meta, parts: &[Part]) -> Result<(), String>;
    /// `durable` bytes of this part are now safely on disk.
    fn durable(&self, part: u32, durable: u64) -> Result<(), String>;
    fn received(&self, bytes: usize);
}

#[derive(Debug, Clone)]
pub struct Saved {
    pub validator: Validator,
    pub total: u64,
    pub parts: Vec<Part>,
}

pub struct Request {
    pub job: ApprovedJob,
    pub part_file: PathBuf,
    pub saved: Option<Saved>,
    pub connections: usize,
    pub stop: CancellationToken,
}

#[derive(Debug, Clone)]
pub struct Tuning {
    pub min_part: u64,
    pub max_part: u64,
    pub retries: u32,
    pub first_wait: Duration,
    pub longest_wait: Duration,
    pub sync_every: Duration,
    pub sync_bytes: u64,
}
impl Default for Tuning {
    fn default() -> Self {
        Self {
            min_part: 4 << 20,
            max_part: 64 << 20,
            retries: 5,
            first_wait: Duration::from_secs(1),
            longest_wait: Duration::from_secs(60),
            sync_every: Duration::from_secs(2),
            sync_bytes: 32 << 20,
        }
    }
}

pub struct HttpEngine {
    public: Client,
    any: Client,
    tuning: Tuning,
    pub limiter: Arc<Limiter>,
}

/// Everything the connections of one download share.
struct Shared {
    client: Client,
    req: Request,
    validator: Option<Validator>,
    total: Option<u64>,
    queue: Mutex<VecDeque<Part>>,
    workers: AtomicUsize,
    observer: Arc<dyn Observer>,
    /// Stops the other connections when one fails.
    halt: CancellationToken,
}

impl HttpEngine {
    pub fn new(limiter: Arc<Limiter>, tuning: Tuning) -> Result<Self, EngineError> {
        Ok(Self { public: http::client(false)?, any: http::client(true)?, tuning, limiter })
    }

    fn client(&self, job: &ApprovedJob) -> Client {
        if job.allow_private() { self.any.clone() } else { self.public.clone() }
    }

    /// A request that names the website the media was found on, if it is known.
    fn get(&self, client: &Client, job: &ApprovedJob, url: &Url) -> RequestBuilder {
        http::with_referer(client.get(url.clone()), job.referer())
    }

    /// Asks the server about a file without downloading it.
    pub async fn check(&self, job: &ApprovedJob) -> Result<Meta, EngineError> {
        Ok(http::probe(self.get(&self.client(job), job, job.url()), job.url()).await?.0)
    }

    /// Fetches a small text document, such as a playlist, up to `max` bytes.
    /// Returns the address it finally came from, for resolving relative links.
    pub async fn fetch_small(
        &self,
        job: &ApprovedJob,
        url: &Url,
        max: usize,
        stop: &CancellationToken,
    ) -> Result<(Url, Vec<u8>), EngineError> {
        guard(job, url)?;
        let mut tries = 0;
        loop {
            let r = tokio::select! {
                _ = stop.cancelled() => return Err(EngineError::Stopped),
                r = self.try_small(job, url, max) => r,
            };
            if let Some(v) = self.settle(r, &mut tries, stop).await? {
                return Ok(v);
            }
        }
    }

    /// Reads a small document once, for someone who waits for the answer.
    pub async fn peek(&self, job: &ApprovedJob, url: &Url, max: usize) -> Result<(Url, Vec<u8>), EngineError> {
        guard(job, url)?;
        self.try_small(job, url, max).await
    }

    async fn try_small(&self, job: &ApprovedJob, url: &Url, max: usize) -> Result<(Url, Vec<u8>), EngineError> {
        let r = self.get(&self.client(job), job, url).send().await?;
        http::check_status(&r)?;
        let from = r.url().clone();
        let mut body = Vec::new();
        let mut stream = r.bytes_stream();
        while let Some(block) = stream.next().await {
            body.extend_from_slice(&block?);
            if body.len() > max {
                return Err(EngineError::State("document is too large".into()));
            }
        }
        Ok((from, body))
    }

    /// Fetches one media segment. The file appears at `to` only when complete.
    /// `received` gets a negative number when a failed try is thrown away.
    pub async fn fetch_segment(
        &self,
        job: &ApprovedJob,
        url: &Url,
        range: Option<(u64, u64)>,
        to: &Path,
        stop: &CancellationToken,
        received: &(dyn Fn(i64) + Send + Sync),
    ) -> Result<(), EngineError> {
        guard(job, url)?;
        static ATTEMPT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let mut tries = 0;
        loop {
            // A new name each time, so a late write of a stopped attempt can
            // never reach the file of a newer one.
            let attempt = ATTEMPT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let temp = to.with_extension(format!("{attempt}.new"));
            let mut count = 0u64;
            let r = tokio::select! {
                biased;
                _ = stop.cancelled() => Err(EngineError::Stopped),
                r = self.try_segment(job, url, range, &temp, received, &mut count) => r,
            };
            if r.is_err() {
                received(-(count as i64));
                let _ = tokio::fs::remove_file(&temp).await;
            }
            if self.settle(r, &mut tries, stop).await?.is_some() {
                return Ok(tokio::fs::rename(&temp, to).await?);
            }
        }
    }

    async fn try_segment(
        &self,
        job: &ApprovedJob,
        url: &Url,
        range: Option<(u64, u64)>,
        temp: &Path,
        received: &(dyn Fn(i64) + Send + Sync),
        count: &mut u64,
    ) -> Result<(), EngineError> {
        let mut b = self.get(&self.client(job), job, url).header(header::ACCEPT_ENCODING, "identity");
        if let Some((from, len)) = range {
            let last = from.checked_add(len).and_then(|e| e.checked_sub(1)).ok_or(EngineError::BadRange)?;
            b = b.header(header::RANGE, format!("bytes={from}-{last}"));
        }
        let r = b.send().await?;
        http::check_status(&r)?;
        if let Some((from, len)) = range
            && http::content_range(r.headers()).map(|(a, b, _)| (a, b + 1 - a.min(b))) != Some((from, len))
        {
            return Err(EngineError::BadRange);
        }
        let mut file = BufWriter::new(File::create(temp).await?);
        let mut stream = r.bytes_stream();
        while let Some(block) = stream.next().await {
            let block = block?;
            self.limiter.take(block.len()).await;
            file.write_all(&block).await?;
            *count += block.len() as u64;
            received(block.len() as i64);
        }
        if range.is_some_and(|(_, len)| len != *count) {
            return Err(EngineError::Incomplete);
        }
        file.flush().await?;
        Ok(file.get_ref().sync_data().await?)
    }

    /// Passes a result on, or waits and returns `None` when it is worth
    /// another try.
    async fn settle<T>(
        &self,
        r: Result<T, EngineError>,
        tries: &mut u32,
        stop: &CancellationToken,
    ) -> Result<Option<T>, EngineError> {
        match r {
            Err(e) if e.is_retryable() && *tries < self.tuning.retries => {
                self.wait(&e, *tries, stop).await?;
                *tries += 1;
                Ok(None)
            }
            other => other.map(Some),
        }
    }

    /// Downloads into `part_file`. On success the file is complete and on disk.
    pub async fn run(&self, req: Request, observer: Arc<dyn Observer>) -> Result<(), EngineError> {
        debug_assert_eq!(req.job.kind(), DownloadKind::File);
        let client = self.client(&req.job);
        let mut req = req;
        if let Some(saved) = usable(req.saved.take(), &req.part_file).await {
            let again = Request {
                job: req.job.clone(),
                part_file: req.part_file.clone(),
                saved: None,
                connections: req.connections,
                stop: req.stop.clone(),
            };
            match self
                .transfer(&client, again, Some(saved.validator), Some(saved.total), saved.parts, None, &observer)
                .await
            {
                // The old bytes belong to another version. Start again cleanly.
                Err(EngineError::SourceChanged) => {}
                other => return other,
            }
        }
        for attempt in 0..2 {
            let (meta, body) = self.probe(&client, &req).await?;
            let parts = plan(&meta, &self.tuning);
            create(&req.part_file, meta.total.filter(|_| meta.ranges)).await?;
            observer.planned(&meta, &parts).map_err(EngineError::State)?;
            let again = Request {
                job: req.job.clone(),
                part_file: req.part_file.clone(),
                saved: None,
                // Servers behind one name can disagree about versions. One
                // connection avoids that on the second try.
                connections: if attempt == 0 && meta.ranges { req.connections } else { 1 },
                stop: req.stop.clone(),
            };
            let validator = meta.validator.filter(|_| meta.ranges);
            match self.transfer(&client, again, validator, meta.total, parts, body, &observer).await {
                Err(EngineError::SourceChanged) if attempt == 0 => {}
                other => return other,
            }
        }
        Err(EngineError::SourceChanged)
    }

    async fn probe(&self, client: &Client, req: &Request) -> Result<(Meta, Option<Response>), EngineError> {
        let mut tries = 0;
        loop {
            let r = tokio::select! {
                _ = req.stop.cancelled() => return Err(EngineError::Stopped),
                r = http::probe(self.get(client, &req.job, req.job.url()), req.job.url()) => r,
            };
            if let Some(v) = self.settle(r, &mut tries, &req.stop).await? {
                return Ok(v);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn transfer(
        &self,
        client: &Client,
        req: Request,
        validator: Option<Validator>,
        total: Option<u64>,
        parts: Vec<Part>,
        mut body: Option<Response>,
        observer: &Arc<dyn Observer>,
    ) -> Result<(), EngineError> {
        let queue: VecDeque<Part> = parts.into_iter().filter(|p| !p.is_complete()).collect();
        let count = req.connections.clamp(1, 16).min(queue.len());
        let shared = Arc::new(Shared {
            client: client.clone(),
            halt: req.stop.child_token(),
            req,
            validator,
            total,
            queue: Mutex::new(queue),
            workers: AtomicUsize::new(count),
            observer: observer.clone(),
        });
        let mut running = futures_util::stream::FuturesUnordered::new();
        for _ in 0..count {
            running.push(self.worker(shared.clone(), body.take()));
        }
        let mut first = None;
        while let Some(r) = running.next().await {
            if let Err(e) = r {
                shared.halt.cancel();
                // Keep the real cause, not the stops it triggered.
                if !matches!(e, EngineError::Stopped) || first.is_none() {
                    first.get_or_insert(e);
                }
            }
        }
        if let Some(e) = first {
            return Err(if shared.req.stop.is_cancelled() { EngineError::Stopped } else { e });
        }
        let size = tokio::fs::metadata(&shared.req.part_file).await?.len();
        if total.is_some_and(|t| t != size) {
            return Err(EngineError::Incomplete);
        }
        Ok(())
    }

    async fn worker(&self, s: Arc<Shared>, mut body: Option<Response>) -> Result<(), EngineError> {
        let mut file = OpenOptions::new().write(true).open(&s.req.part_file).await?;
        loop {
            let Some(mut part) = s.queue.lock().unwrap().pop_front() else { return Ok(()) };
            let mut tries = 0;
            loop {
                let before = part.durable;
                let Err(e) = self.fetch(&s, &mut file, &mut part, body.take()).await else { break };
                if !e.is_retryable() {
                    return Err(e);
                }
                if part.durable > before {
                    tries = 0;
                }
                // A busy site may dislike several connections, so use fewer.
                if matches!(e, EngineError::Busy { .. })
                    && s.workers.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| (n > 1).then(|| n - 1)).is_ok()
                {
                    s.queue.lock().unwrap().push_front(part);
                    return Ok(());
                }
                if tries >= self.tuning.retries {
                    return Err(e);
                }
                self.wait(&e, tries, &s.halt).await?;
                tries += 1;
            }
        }
    }

    async fn wait(&self, e: &EngineError, tries: u32, stop: &CancellationToken) -> Result<(), EngineError> {
        let mut wait = (self.tuning.first_wait * 2u32.pow(tries.min(10))).min(self.tuning.longest_wait);
        if let EngineError::Busy { retry_after: Some(asked) } = e {
            if *asked > self.tuning.longest_wait {
                return Err(EngineError::Busy { retry_after: Some(*asked) });
            }
            wait = wait.max(*asked);
        }
        tokio::select! {
            _ = stop.cancelled() => Err(EngineError::Stopped),
            _ = tokio::time::sleep(wait) => Ok(()),
        }
    }

    /// Downloads one part, continuing after its durable bytes.
    async fn fetch(
        &self,
        s: &Shared,
        file: &mut File,
        part: &mut Part,
        body: Option<Response>,
    ) -> Result<(), EngineError> {
        if s.validator.is_none() && part.durable > 0 {
            // Nothing proves that the file is unchanged, so begin again.
            part.durable = 0;
            file.set_len(0).await?;
            s.observer.durable(part.index, 0).map_err(EngineError::State)?;
        }
        let offset = part.start + part.durable;
        let response = match body {
            Some(r) => r,
            None => {
                let send = self.ask(s, part, offset);
                tokio::select! {
                    _ = s.halt.cancelled() => return Err(EngineError::Stopped),
                    r = send => r?,
                }
            }
        };
        file.seek(SeekFrom::Start(offset)).await?;
        let mut out = BufWriter::with_capacity(256 * 1024, file);
        let mut written = part.durable;
        let result = self.copy(s, &mut out, part, &mut written, response).await;
        // Save what arrived, also after a pause or a failure.
        let saved = save(&mut out, s, part, written).await;
        result?;
        saved?;
        match part.end {
            Some(end) if part.start + written != end + 1 => Err(EngineError::Incomplete),
            _ => Ok(()),
        }
    }

    async fn ask(&self, s: &Shared, part: &Part, offset: u64) -> Result<Response, EngineError> {
        let mut b = self.get(&s.client, &s.req.job, s.req.job.url()).header(header::ACCEPT_ENCODING, "identity");
        if let (Some(v), Some(end)) = (&s.validator, part.end) {
            b = b.header(header::RANGE, format!("bytes={offset}-{end}")).header(header::IF_RANGE, v.value());
        }
        let r = b.send().await?;
        http::check_status(&r).map_err(|e| match e {
            EngineError::Status(416) => EngineError::SourceChanged,
            e => e,
        })?;
        let Some(v) = &s.validator else { return Ok(r) };
        if r.status() != StatusCode::PARTIAL_CONTENT {
            return Err(EngineError::SourceChanged);
        }
        let same_version = match v {
            Validator::Etag(e) => http::text(r.headers(), header::ETAG).is_none_or(|got| got == e),
            Validator::LastModified(m) => http::text(r.headers(), header::LAST_MODIFIED).is_none_or(|got| got == m),
        };
        if !same_version {
            return Err(EngineError::SourceChanged);
        }
        match http::content_range(r.headers()) {
            Some((from, to, total)) if from == offset && Some(to) <= part.end => {
                if total.is_some() && total != s.total { Err(EngineError::SourceChanged) } else { Ok(r) }
            }
            _ => Err(EngineError::BadRange),
        }
    }

    async fn copy(
        &self,
        s: &Shared,
        out: &mut BufWriter<&mut File>,
        part: &mut Part,
        written: &mut u64,
        r: Response,
    ) -> Result<(), EngineError> {
        let room = part.end.map(|e| e + 1 - part.start);
        let mut last_save = Instant::now();
        let mut stream = r.bytes_stream();
        loop {
            let next = tokio::select! {
                biased;
                _ = s.halt.cancelled() => return Err(EngineError::Stopped),
                n = stream.next() => n,
            };
            let Some(block) = next else { return Ok(()) };
            let block = block?;
            if room.is_some_and(|room| *written + block.len() as u64 > room) {
                return Err(EngineError::BadRange);
            }
            tokio::select! {
                biased;
                _ = s.halt.cancelled() => return Err(EngineError::Stopped),
                _ = self.limiter.take(block.len()) => {}
            }
            out.write_all(&block).await?;
            *written += block.len() as u64;
            s.observer.received(block.len());
            if last_save.elapsed() >= self.tuning.sync_every || *written - part.durable >= self.tuning.sync_bytes {
                save(out, s, part, *written).await?;
                last_save = Instant::now();
            }
        }
    }
}

/// Playlists can name any address, so each one is checked like a typed link.
/// Names are checked again after DNS lookup.
fn guard(job: &ApprovedJob, url: &Url) -> Result<(), EngineError> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err(EngineError::BadRedirect);
    }
    if !job.allow_private() && is_private_host(url) {
        return Err(EngineError::PrivateAddress);
    }
    Ok(())
}

async fn save(out: &mut BufWriter<&mut File>, s: &Shared, part: &mut Part, written: u64) -> Result<(), EngineError> {
    if written == part.durable {
        return Ok(());
    }
    out.flush().await?;
    out.get_ref().sync_data().await?;
    part.durable = written;
    s.observer.durable(part.index, written).map_err(EngineError::State)
}

fn plan(meta: &Meta, t: &Tuning) -> Vec<Part> {
    let Some(total) = meta.total.filter(|_| meta.ranges) else {
        let end = meta.total.and_then(|t| t.checked_sub(1));
        if meta.total == Some(0) {
            return vec![];
        }
        return vec![Part { index: 0, start: 0, end, durable: 0 }];
    };
    // More parts than connections, so quick connections take over remaining work.
    let size = (total / 32).clamp(t.min_part, t.max_part);
    (0..total.div_ceil(size))
        .map(|i| Part { index: i as u32, start: i * size, end: Some(((i + 1) * size).min(total) - 1), durable: 0 })
        .collect()
}

async fn create(path: &Path, size: Option<u64>) -> Result<(), EngineError> {
    let f = OpenOptions::new().write(true).create(true).truncate(true).open(path).await?;
    if let Some(size) = size {
        f.set_len(size).await?;
    }
    f.sync_all().await?;
    Ok(())
}

/// Saved progress counts only if the partial file is still whole.
async fn usable(saved: Option<Saved>, path: &Path) -> Option<Saved> {
    let saved = saved?;
    let size = tokio::fs::metadata(path).await.ok()?.len();
    (size == saved.total && !saved.parts.is_empty()).then_some(saved)
}
