//! Describes a video page of a website that the app knows.

use crate::Service;
use base64::Engine;
use serde::Serialize;
use std::time::Duration;
use udm_core::{
    DownloadId, DownloadKind,
    policy::{self, Candidate},
};
use udm_sites::Access;
use url::Url;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteInfo {
    pub site: &'static str,
    pub name: &'static str,
    pub drm: bool,
    pub message: &'static str,
    /// The details are missing when the site does not give them without an account.
    pub title: Option<String>,
    pub author: Option<String>,
    pub seconds: Option<u64>,
    /// A `data:` link, so that showing it contacts nobody.
    pub thumbnail: Option<String>,
    pub official: Option<OfficialPage>,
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
            message: site.message(),
            title: None,
            author: None,
            seconds: None,
            thumbnail: None,
            official: site.official().map(|o| OfficialPage { label: o.label, url: o.url }),
        };
        let Some(ask) = site.video(&url).and_then(|v| site.details_url(&v)) else { return Some(info) };
        let Some(details) = self.read_small(&ask, 256 << 10).await.and_then(|b| site.read_details(&b)) else {
            return Some(info);
        };
        if let Some(link) = details.thumbnail {
            info.thumbnail = self.read_small(link.as_str(), max_thumbnail).await.and_then(|b| picture(&b));
        }
        (info.title, info.author, info.seconds) = (details.title, details.author, details.seconds);
        Some(info)
    }

    async fn read_small(&self, url: &str, max: usize) -> Option<Vec<u8>> {
        let c = Candidate {
            url: url.into(),
            kind: DownloadKind::File,
            page_origin: None,
            suggested_name: None,
            title: None,
            encrypted_media_seen: false,
        };
        let job = policy::approve(DownloadId::new(), &c, &self.context(false)).ok()?;
        let read = tokio::time::timeout(Duration::from_secs(8), self.0.engine.peek(&job, job.url(), max)).await;
        read.ok()?.ok().map(|(_, body)| body)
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
