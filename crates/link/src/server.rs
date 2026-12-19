//! The app's side of the connection.

use crate::{
    protocol::{Client, ErrorCode, Reply, ReplyBody, Request, RequestBody, VERSIONS},
    read_frame,
    transport::Listener,
    write_frame,
};
use std::{
    io,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::{Semaphore, broadcast},
};
use udm_service::{AddOptions, Added, Options, Pick, Qualities, Service, ServiceError};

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
        while let Some(body) = read_frame(&mut socket).await? {
            let reply = self.answer(&client, &body).await;
            write_frame(&mut socket, &reply.to_bytes()).await?;
        }
        Ok(())
    }

    async fn answer(&self, client: &Client, body: &[u8]) -> Reply {
        let raw: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
        let request_id: String = raw["requestId"].as_str().unwrap_or_default().chars().take(64).collect();
        // An unknown version gets an answer that both sides can read.
        let asked = raw["v"].as_u64().unwrap_or(1);
        let v = u32::try_from(asked).ok().filter(|v| VERSIONS.contains(v)).unwrap_or(1);
        if asked != u64::from(v) {
            return Reply::error(v, request_id, ErrorCode::VersionMismatch);
        }
        let Ok(req) = serde_json::from_value::<Request>(raw) else {
            return Reply::error(v, request_id, ErrorCode::BadRequest);
        };
        if request_id.is_empty() {
            return Reply::error(v, request_id, ErrorCode::BadRequest);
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
            RequestBody::Propose { pick: Some(p), .. } if !sensible(&p) => Err(ErrorCode::BadRequest),
            RequestBody::Propose { candidate, take_over, max_height, pick, again } => {
                let options = AddOptions {
                    request_key: Some(format!("{}{request_id}", owner(client))),
                    max_height,
                    pick,
                    // Version 1 cannot ask the user about duplicates.
                    allow_duplicate: again || v == 1 || take_over.is_some(),
                    // That download came from the website itself.
                    offered_by_site: take_over.is_some(),
                    ..Default::default()
                };
                self.propose(candidate, take_over.map(|t| t.total_bytes), options).await
            }
            // Local addresses are refused here too, so an extension cannot use
            // the app to look around the local network.
            RequestBody::Inspect { candidate } => match self.0.service.qualities(candidate, false).await {
                Ok(Qualities::Found { heights }) => Ok(ReplyBody::Qualities { heights }),
                Ok(Qualities::NotAllowed { verdict }) => Ok(ReplyBody::Verdict { verdict }),
                Err(_) => Err(ErrorCode::Unreachable),
            },
            RequestBody::Options { candidate } => match self.0.service.options(candidate, false).await {
                Ok(Options::Found(options)) => Ok(ReplyBody::Options { options }),
                Ok(Options::NotAllowed { verdict }) => Ok(ReplyBody::Verdict { verdict }),
                Err(ServiceError::FfmpegMissing) => Err(ErrorCode::FfmpegMissing),
                Err(ServiceError::Site { code, .. }) => Err(match code {
                    "video_unavailable" => ErrorCode::VideoUnavailable,
                    "site_busy" => ErrorCode::SiteBusy,
                    _ => ErrorCode::SiteFailed,
                }),
                Err(_) => Err(ErrorCode::Unreachable),
            },
            // Only for downloads that this extension added.
            RequestBody::Renew { id, url } => {
                Ok(ReplyBody::Renewed { used: self.0.service.renew_link(id, &url, &owner(client)).unwrap_or(false) })
            }
            RequestBody::Websites {} => Ok(ReplyBody::Websites { state: self.0.service.websites() }),
            RequestBody::Describe { page_url } => {
                let site = self.0.service.describe_site(&page_url, MAX_THUMBNAIL).await;
                Ok(ReplyBody::Site { site: site.map(Box::new) })
            }
            // An extension cannot look up downloads that it did not start.
            RequestBody::Status { id } => match self.0.service.progress_of(id, &owner(client)) {
                Ok(d) => Ok(ReplyBody::Status {
                    id,
                    state: d.state,
                    received: d.received,
                    total: d.total,
                    error_code: d.error_code,
                    name: (v > 1).then_some(d.name),
                }),
                Err(_) => Err(ErrorCode::BadRequest),
            },
        };
        match body {
            Ok(body) => Reply { v, request_id, body },
            Err(code) => Reply::error(v, request_id, code),
        }
    }

    async fn propose(
        &self,
        candidate: udm_core::policy::Candidate,
        take_over: Option<Option<u64>>,
        options: AddOptions,
    ) -> Result<ReplyBody, ErrorCode> {
        if let Some(expected) = take_over
            && !self.0.service.can_take_over(&candidate, expected).await
        {
            return Err(ErrorCode::CannotTakeOver);
        }
        // Local addresses are never confirmed from the browser, only in the app.
        match self.0.service.add(candidate, options) {
            Ok(Added::Accepted { id }) => Ok(ReplyBody::Accepted { id }),
            Ok(Added::NotAllowed { verdict }) => Ok(ReplyBody::Verdict { verdict }),
            Ok(Added::Duplicate { id, name, finished }) => Ok(ReplyBody::Duplicate { id, name, finished }),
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

/// Starts the key of every download that this extension added.
fn owner(c: &Client) -> String {
    format!("{}:{}:", c.browser, c.extension_id)
}
/// Ids come from our own list, so a long one is a mistake or an attack.
fn sensible(p: &Pick) -> bool {
    [&p.video, &p.sound, &p.subtitle].into_iter().flatten().all(|id| id.chars().count() <= 100)
}
