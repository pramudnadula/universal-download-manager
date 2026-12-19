use crate::{Details, Official, Site, ask, oembed, path, plain, query, under};
use url::Url;

pub struct YouTube;

impl Site for YouTube {
    fn id(&self) -> &'static str {
        "youtube"
    }
    fn name(&self) -> &'static str {
        "YouTube"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["youtube.com", "youtu.be", "youtube-nocookie.com"]
    }
    fn media_hosts(&self) -> &'static [&'static str] {
        &["googlevideo.com"]
    }
    fn tool(&self) -> bool {
        true
    }
    fn message(&self) -> &'static str {
        "YouTube does not let other apps save its videos. If you uploaded this video, you can download it in YouTube Studio."
    }
    fn official(&self) -> Option<Official> {
        Some(Official { label: "Open YouTube Studio", url: "https://studio.youtube.com/" })
    }
    fn official_way(&self) -> Option<&'static str> {
        Some("Your own uploads, in YouTube Studio.")
    }
    fn video(&self, url: &Url) -> Option<String> {
        let id = match path(url)[..] {
            ["watch"] => query(url, "v")?,
            ["shorts" | "live" | "embed", id] => id.into(),
            [id] if under(url, &["youtu.be"]) => id.into(),
            _ => return None,
        };
        plain(&id)
            .filter(|i| i.len() == 11 && *i != "videoseries")
            .map(|i| format!("https://www.youtube.com/watch?v={i}"))
    }
    fn serves_video(&self, url: &Url) -> bool {
        under(url, &["googlevideo.com"])
    }
    fn details_url(&self, video: &str) -> Option<String> {
        ask("https://www.youtube.com/oembed?format=json", video)
    }
    fn read_details(&self, answer: &[u8]) -> Option<Details> {
        oembed(answer, &["ytimg.com"])
    }
}
