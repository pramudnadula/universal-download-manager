use crate::{Details, Site, ask, digits, oembed, path, plain, under};
use url::Url;

pub struct TikTok;

impl Site for TikTok {
    fn id(&self) -> &'static str {
        "tiktok"
    }
    fn name(&self) -> &'static str {
        "TikTok"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["tiktok.com"]
    }
    fn media_hosts(&self) -> &'static [&'static str] {
        &["tiktokcdn.com", "tiktokcdn-us.com", "tiktokcdn-eu.com", "tiktokv.com"]
    }
    fn message(&self) -> &'static str {
        "TikTok does not offer its videos to other apps as files, so the app cannot save them."
    }
    fn video(&self, url: &Url) -> Option<String> {
        match path(url)[..] {
            [user, "video", id] => {
                let name = user.strip_prefix('@')?;
                plain(&name.replace('.', "_"))?;
                digits(id).map(|id| format!("https://www.tiktok.com/@{name}/video/{id}"))
            }
            [id] if under(url, &["vm.tiktok.com", "vt.tiktok.com"]) => {
                plain(id).map(|id| format!("https://vm.tiktok.com/{id}/"))
            }
            _ => None,
        }
    }
    /// Its video servers are named like `v16-webapp`, and the links have no ending.
    fn serves_video(&self, url: &Url) -> bool {
        let mut name = url.host_str().unwrap_or_default().bytes();
        name.next() == Some(b'v') && name.next().is_some_and(|b| b.is_ascii_digit())
    }
    fn details_url(&self, video: &str) -> Option<String> {
        ask("https://www.tiktok.com/oembed", video)
    }
    fn read_details(&self, answer: &[u8]) -> Option<Details> {
        oembed(answer, &["tiktokcdn.com", "tiktokcdn-us.com", "tiktokcdn-eu.com"])
    }
}
