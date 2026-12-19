//! The app's side of the connection.

use crate::{
    protocol::{Client, ErrorCode, Reply, ReplyBody, Request, RequestBody, VERSION},
    read_frame,
    transport::Listener,
    write_frame,
};
use std::{
    collections::HashSet,
    io,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::{Semaphore, broadcast},
};
use udm_core::DownloadId;
use udm_service::{AddOptions, Added, Qualities, Service};

const MAX_CLIENTS: usize = 16;
/// A picture grows by a third as text, and must fit in one message.
const MAX_THUMBNAIL: usize = 40 << 10;
const MAX_WAITING: usize = 5;

#[derive(Clone)]
pub struct Link(Arc<State>);
struct State {
    service: Service,
    /// Extensions that are waiting for the user's decision.
    waiting: Mutex<Vec<Client>>,
    changed: broadcast::Sender<()>,
}

impl Link {
    /// Must run inside Tokio.
    pub fn start(service: Service, path: &Path) -> io::Result<Self> {
        let mut listener = Listener::bind(path)?;
        let link = Self(Arc::new(State { service, waiting: Mutex::default(), changed: broadcast::channel(16).0 }));
        let room = Arc::new(Semaphore::new(MAX_CLIENTS));
        let shared = link.clone();
        tokio::spawn(async move {
            loop {
                let socket = match listener.accept().await {
                    Ok(s) => s,
                    Err(_) => {
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        continue;
                    }
                };
                let Ok(place) = room.clone().try_acquire_owned() else { continue };
                let link = shared.clone();
                tokio::spawn(async move {
                    let _place = place;
                    let _ = link.serve(socket).await;
                });
            }
        });
        Ok(link)
    }

    pub fn changes(&self) -> broadcast::Receiver<()> {
        self.0.changed.subscribe()
    }
    pub fn waiting(&self) -> Vec<Client> {
        self.0.waiting.lock().unwrap().clone()
    }
    pub fn decide(&self, c: &Client, approve: bool) -> Result<(), udm_service::StoreError> {
        // Only an extension that really asked can be approved.
        let asked = {
            let mut w = self.0.waiting.lock().unwrap();
            let before = w.len();
            w.retain(|x| x != c);
            w.len() != before
        };
        if asked && approve {
            self.0.service.store().approve_client(&c.browser, &c.extension_id)?;
        }
        let _ = self.0.changed.send(());
        Ok(())
    }

    fn approved(&self, c: &Client) -> bool {
        self.0.service.store().client_approved(&c.browser, &c.extension_id).unwrap_or(false)
    }

    async fn serve(&self, mut socket: impl AsyncRead + AsyncWrite + Unpin) -> io::Result<()> {
        let first = tokio::time::timeout(Duration::from_secs(5), read_frame(&mut socket)).await??;
        let Some(client) = first.and_then(|b| serde_json::from_slice::<Client>(&b).ok()) else { return Ok(()) };
        if client.browser.len() > 32 || client.extension_id.len() > 128 {
            return Ok(());
        }
        let mut mine = HashSet::new();
        while let Some(body) = read_frame(&mut socket).await? {
            let reply = self.answer(&client, &body, &mut mine).await;
            write_frame(&mut socket, &reply.to_bytes()).await?;
        }
        Ok(())
    }

    async fn answer(&self, client: &Client, body: &[u8], mine: &mut HashSet<DownloadId>) -> Reply {
        let raw: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
        let request_id: String = raw["requestId"].as_str().unwrap_or_default().chars().take(64).collect();
        if raw["v"].as_u64().is_some_and(|v| v != u64::from(VERSION)) {
            return Reply::error(request_id, ErrorCode::VersionMismatch);
        }
        let Ok(req) = serde_json::from_value::<Request>(raw) else {
            return Reply::error(request_id, ErrorCode::BadRequest);
        };
        if request_id.is_empty() {
            return Reply::error(request_id, ErrorCode::BadRequest);
        }
        let approved = self.approved(client);
        let body = match req.body {
            RequestBody::Hello {} => {
                if !approved {
                    self.ask(client);
                }
                Ok(ReplyBody::Ready { approved, app_version: env!("CARGO_PKG_VERSION").into() })
            }
            _ if !approved => Err(ErrorCode::NotApproved),
            RequestBody::Propose { candidate, take_over, max_height } => {
                let key = format!("{}:{}:{request_id}", client.browser, client.extension_id);
                self.propose(candidate, take_over.map(|t| t.total_bytes), max_height, key).await
            }
            // Local addresses are refused here too, so an extension cannot use
            // the app to look around the local network.
            RequestBody::Inspect { candidate } => match self.0.service.qualities(candidate, false).await {
                Ok(Qualities::Found { heights }) => Ok(ReplyBody::Qualities { heights }),
                Ok(Qualities::NotAllowed { verdict }) => Ok(ReplyBody::Verdict { verdict }),
                Err(_) => Err(ErrorCode::Unreachable),
            },
            RequestBody::Describe { page_url } => {
                let site = self.0.service.describe_site(&page_url, MAX_THUMBNAIL).await;
                Ok(ReplyBody::Site { site: site.map(Box::new) })
            }
            RequestBody::Status { id } if mine.contains(&id) => match self.0.service.get(id) {
                Ok(v) => Ok(ReplyBody::Status {
                    id,
                    state: v.state,
                    received: v.received,
                    total: v.total,
                    error_code: v.error_code,
                }),
                Err(_) => Err(ErrorCode::BadRequest),
            },
            // An extension cannot look up downloads that it did not start.
            RequestBody::Status { .. } => Err(ErrorCode::BadRequest),
        };
        match body {
            Ok(body) => {
                if let ReplyBody::Accepted { id } = body {
                    mine.insert(id);
                }
                Reply { v: VERSION, request_id, body }
            }
            Err(code) => Reply::error(request_id, code),
        }
    }

    async fn propose(
        &self,
        candidate: udm_core::policy::Candidate,
        take_over: Option<Option<u64>>,
        max_height: Option<u64>,
        key: String,
    ) -> Result<ReplyBody, ErrorCode> {
        if let Some(expected) = take_over
            && !self.0.service.can_take_over(&candidate, expected).await
        {
            return Err(ErrorCode::CannotTakeOver);
        }
        // Local addresses are never confirmed from the browser, only in the app.
        // A download that the browser already started came from the site itself.
        let offered_by_site = take_over.is_some();
        let options = AddOptions { request_key: Some(key), max_height, offered_by_site, ..Default::default() };
        match self.0.service.add(candidate, options) {
            Ok(Added::Accepted { id }) => Ok(ReplyBody::Accepted { id }),
            Ok(Added::NotAllowed { verdict }) => Ok(ReplyBody::Verdict { verdict }),
            Err(_) => Err(ErrorCode::Busy),
        }
    }

    fn ask(&self, c: &Client) {
        let mut w = self.0.waiting.lock().unwrap();
        if !w.contains(c) && w.len() < MAX_WAITING {
            w.push(c.clone());
            let _ = self.0.changed.send(());
        }
    }
}
