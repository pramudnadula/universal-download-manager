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
        "Twitch gives clip files only to the channel's owner and editors, and this app cannot connect to it yet."
    }
    fn official(&self) -> Option<Official> {
        Some(Official { label: "Open your Twitch dashboard", url: "https://dashboard.twitch.tv/" })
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
