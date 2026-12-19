use crate::{Site, path, plain};
use url::Url;

pub struct Instagram;

impl Site for Instagram {
    fn id(&self) -> &'static str {
        "instagram"
    }
    fn name(&self) -> &'static str {
        "Instagram"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["instagram.com"]
    }
    fn media_hosts(&self) -> &'static [&'static str] {
        &["cdninstagram.com"]
    }
    fn message(&self) -> &'static str {
        "Instagram gives video files to other apps only for accounts you manage, and this app cannot connect to it yet."
    }
    fn video(&self, url: &Url) -> Option<String> {
        match path(url)[..] {
            ["p" | "reel" | "reels" | "tv", id, ..] | [_, "p" | "reel", id] => {
                plain(id).map(|id| format!("https://www.instagram.com/p/{id}/"))
            }
            _ => None,
        }
    }
}
