use crate::{Site, digits, path, plain, query, under};
use url::Url;

pub struct Facebook;

impl Site for Facebook {
    fn id(&self) -> &'static str {
        "facebook"
    }
    fn name(&self) -> &'static str {
        "Facebook"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["facebook.com", "fb.watch"]
    }
    fn media_hosts(&self) -> &'static [&'static str] {
        &["fbcdn.net"]
    }
    fn tool(&self) -> bool {
        true
    }
    fn message(&self) -> &'static str {
        "Facebook gives video files to other apps only for accounts you manage, and this app cannot connect to it yet."
    }
    fn official_way(&self) -> Option<&'static str> {
        Some("Videos of accounts you manage, through Meta.")
    }
    fn video(&self, url: &Url) -> Option<String> {
        let p = path(url);
        if under(url, &["fb.watch"]) {
            return plain(p.first()?).map(|id| format!("https://fb.watch/{id}/"));
        }
        let id = match p[..] {
            ["watch"] | ["video.php"] => query(url, "v")?,
            ["reel", id] | [_, "videos", id] | [_, "videos", _, id] => id.into(),
            _ => return None,
        };
        digits(&id).map(|id| format!("https://www.facebook.com/watch/?v={id}"))
    }
}
