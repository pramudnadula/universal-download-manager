//! Describes a video page of a website that the app knows.

use crate::{Save, Service};
use base64::Engine;
use serde::Serialize;
use std::time::Duration;
use udm_core::{
    DownloadId, DownloadKind,
    policy::{self, Candidate},
};
use udm_engine::EngineError;
use udm_sites::{Access, Leads};
use url::Url;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteInfo {
    pub site: &'static str,
    pub name: &'static str,
    pub drm: bool,
    pub message: String,
    /// Whether the app can save the video of this page.
    pub save: Save,
    /// The details are missing when the site does not give them without an account.
    pub title: Option<String>,
    pub author: Option<String>,
    pub seconds: Option<u64>,
    /// A `data:` link, so that showing it contacts nobody.
    pub thumbnail: Option<String>,
    pub official: Option<OfficialPage>,
    pub link: LinkKind,
    pub lookup: Lookup,
    /// The same in words, for the user.
    pub lookup_text: String,
    /// How the site itself gives the file. Empty if we found no way.
    pub official_way: Option<&'static str>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    Video,
    /// It may hold a video or not.
    Post,
    Other,
}
/// What the site's official service said about the video.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Lookup {
    Found,
    /// Only the author, for example.
    Partly,
    /// The service answered without a title or author. Some sites also answer
    /// like this for videos that do not exist.
    Empty,
    Refused,
    NoAnswer,
    /// We know no service that this app may ask without an account.
    NoService,
    /// The link is not a video, so nobody was asked.
    NotAsked,
}
impl Lookup {
    fn text(self, site: &str) -> String {
        match self {
            Self::Found => format!("Found, from {site}."),
            Self::Partly => format!("{site} gives only the author."),
            Self::Empty => format!("{site} answered without a title."),
            Self::Refused => {
                format!("{site} gives no details for this video. It may be private, removed or limited to {site}.")
            }
            Self::NoAnswer => format!("{site} could not be reached for details."),
            Self::NoService => format!("The app has no confirmed way to ask {site}."),
            Self::NotAsked => "The page's address does not name one video.".into(),
        }
    }
}
#[derive(Debug, Clone, Serialize)]
pub struct OfficialPage {
    pub label: &'static str,
    pub url: &'static str,
}

impl Service {
    /// Call this only after a click, because it asks the website's official
    /// service about the video. `None` means that the app does not know the site.
    pub async fn describe_site(&self, page: &str, max_thumbnail: usize) -> Option<SiteInfo> {
        let url = Url::parse(page.trim()).ok().filter(|u| matches!(u.scheme(), "http" | "https"))?;
        let site = udm_sites::of_link(&url)?;
        let mut info = SiteInfo {
            site: site.id(),
            name: site.name(),
            drm: site.access() == Access::Drm,
            message: self.not_yet(site, page).unwrap_or_else(|| site.message().into()),
            save: self.can_save(page),
            title: None,
            author: None,
            seconds: None,
            thumbnail: None,
            official: site.official().map(|o| OfficialPage { label: o.label, url: o.url }),
            link: match site.leads(&url) {
                Leads::Video => LinkKind::Video,
                Leads::Post => LinkKind::Post,
                Leads::Other => LinkKind::Other,
            },
            lookup: Lookup::NotAsked,
            lookup_text: String::new(),
            official_way: site.official_way(),
        };
        if info.link == LinkKind::Other && site.tool() && self.tools().available {
            info.save = Save::OpenVideo;
            info.message = "Open the page of one video, then look again.".into();
        }
        info.lookup = self.look_up(site, &url, &mut info, max_thumbnail).await;
        info.lookup_text = info.lookup.text(info.name);
        Some(info)
    }

    async fn look_up(
        &self,
        site: &'static dyn udm_sites::Site,
        url: &Url,
        info: &mut SiteInfo,
        max_thumbnail: usize,
    ) -> Lookup {
        let Some(video) = site.video(url) else { return Lookup::NotAsked };
        let Some(ask) = site.details_url(&video) else { return Lookup::NoService };
        let body = match self.read_small(&ask, 256 << 10).await {
            Ok(b) => b,
            Err(e) => return refusal(&e),
        };
        let Some(details) = site.read_details(&body) else { return Lookup::Empty };
        if let Some(link) = details.thumbnail {
            info.thumbnail = self.read_small(link.as_str(), max_thumbnail).await.ok().and_then(|b| picture(&b));
        }
        (info.title, info.author, info.seconds) = (details.title, details.author, details.seconds);
        match (&info.title, &info.author) {
            (Some(_), _) => Lookup::Found,
            (None, Some(_)) => Lookup::Partly,
            (None, None) => Lookup::Empty,
        }
    }

    async fn read_small(&self, url: &str, max: usize) -> Result<Vec<u8>, EngineError> {
        let c = Candidate {
            url: url.into(),
            kind: DownloadKind::File,
            page_origin: None,
            suggested_name: None,
            title: None,
            encrypted_media_seen: false,
        };
        let job = policy::approve(DownloadId::new(), &c, &self.context(false)).map_err(|_| EngineError::Forbidden)?;
        let read = tokio::time::timeout(Duration::from_secs(8), self.0.engine.peek(&job, job.url(), max)).await;
        read.map_err(|_| EngineError::Incomplete)?.map(|(_, body)| body)
    }
}

/// A site that says no is something else than a site that cannot be reached.
fn refusal(e: &EngineError) -> Lookup {
    match e {
        EngineError::LoginRequired | EngineError::Forbidden | EngineError::NotFound => Lookup::Refused,
        // YouTube answers 400 for videos that do not exist.
        EngineError::Status(400..=499) if !e.is_retryable() => Lookup::Refused,
        _ => Lookup::NoAnswer,
    }
}

/// Only real pictures pass, whatever the server calls them.
fn picture(bytes: &[u8]) -> Option<String> {
    let kind = match bytes {
        [0xff, 0xd8, 0xff, ..] => "jpeg",
        [0x89, b'P', b'N', b'G', ..] => "png",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "webp",
        _ => return None,
    };
    Some(format!("data:image/{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_is_not_a_failed_connection() {
        for (e, want) in [
            (EngineError::NotFound, Lookup::Refused),
            (EngineError::Status(400), Lookup::Refused),
            (EngineError::Status(408), Lookup::NoAnswer),
            (EngineError::Status(500), Lookup::NoAnswer),
            (EngineError::Busy { retry_after: None }, Lookup::NoAnswer),
            (EngineError::Incomplete, Lookup::NoAnswer),
        ] {
            assert_eq!(refusal(&e), want, "{e}");
        }
    }
}
