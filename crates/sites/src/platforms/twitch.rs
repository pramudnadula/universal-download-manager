use crate::{Official, Site, digits, path, plain, under};
use url::Url;

pub struct Twitch;

impl Site for Twitch {
    fn id(&self) -> &'static str {
        "twitch"
    }
    fn name(&self) -> &'static str {
        "Twitch"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["twitch.tv"]
    }
    fn media_hosts(&self) -> &'static [&'static str] {
        &["ttvnw.net", "twitchcdn.net"]
    }
    fn message(&self) -> &'static str {
        "Twitch's terms forbid downloading, except where Twitch itself offers it."
    }
    fn official(&self) -> Option<Official> {
        Some(Official { label: "Open your Twitch dashboard", url: "https://dashboard.twitch.tv/" })
    }
    fn official_way(&self) -> Option<&'static str> {
        Some("A channel's owner and editors can download its videos in the dashboard.")
    }
    fn video(&self, url: &Url) -> Option<String> {
        match path(url)[..] {
            ["videos", id] => digits(id).map(|id| format!("https://www.twitch.tv/videos/{id}")),
            [_, "clip", id] => plain(id).map(|id| format!("https://clips.twitch.tv/{id}")),
            [id] if under(url, &["clips.twitch.tv"]) => plain(id).map(|id| format!("https://clips.twitch.tv/{id}")),
            _ => None,
        }
    }
}
