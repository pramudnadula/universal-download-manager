use crate::{Site, path, plain, under};
use url::Url;

pub struct Reddit;

impl Site for Reddit {
    fn id(&self) -> &'static str {
        "reddit"
    }
    fn name(&self) -> &'static str {
        "Reddit"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["reddit.com", "redd.it"]
    }
    fn message(&self) -> &'static str {
        "Reddit does not offer its videos to other apps as files, so the app cannot save them."
    }
    fn has_posts(&self) -> bool {
        true
    }
    fn video(&self, url: &Url) -> Option<String> {
        let id = match path(url)[..] {
            ["r" | "user", _, "comments", id, ..] | ["comments", id, ..] => id,
            [id] if under(url, &["redd.it"]) && !under(url, &["i.redd.it", "preview.redd.it"]) => id,
            _ => return None,
        };
        plain(id).map(|id| format!("https://www.reddit.com/comments/{id}"))
    }
}
