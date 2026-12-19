use crate::{Details, Site, ask, digits, oembed, path, plain};
use url::Url;

pub struct X;

impl Site for X {
    fn id(&self) -> &'static str {
        "x"
    }
    fn name(&self) -> &'static str {
        "X"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["x.com", "twitter.com"]
    }
    fn media_hosts(&self) -> &'static [&'static str] {
        &["video.twimg.com"]
    }
    fn message(&self) -> &'static str {
        "We could not confirm that X lets people save its videos with other apps, so this app does not offer them."
    }
    fn video(&self, url: &Url) -> Option<String> {
        match path(url)[..] {
            [user, "status", id, ..] => Some(format!("https://x.com/{}/status/{}", plain(user)?, digits(id)?)),
            _ => None,
        }
    }
    fn details_url(&self, video: &str) -> Option<String> {
        ask("https://publish.x.com/oembed", video)
    }
    fn read_details(&self, answer: &[u8]) -> Option<Details> {
        oembed(answer, &["twimg.com"])
    }
}
