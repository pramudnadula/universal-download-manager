use crate::{Details, Site, path, picture, plain, query, text, under};
use url::Url;

pub struct Dailymotion;

impl Site for Dailymotion {
    fn id(&self) -> &'static str {
        "dailymotion"
    }
    fn name(&self) -> &'static str {
        "Dailymotion"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["dailymotion.com", "dai.ly"]
    }
    fn media_hosts(&self) -> &'static [&'static str] {
        &["dmcdn.net"]
    }
    fn message(&self) -> &'static str {
        "Dailymotion offers video files only to its partners, for their own videos, so the app cannot save this one."
    }
    fn official_way(&self) -> Option<&'static str> {
        Some("Partners can download their own videos.")
    }
    fn video(&self, url: &Url) -> Option<String> {
        let id = match path(url)[..] {
            ["video", id] | ["embed", "video", id] => id.into(),
            [id] if under(url, &["dai.ly"]) => id.into(),
            ["player", _] | ["player.html"] => query(url, "video")?,
            _ => return None,
        };
        plain(&id).map(|id| format!("https://www.dailymotion.com/video/{id}"))
    }
    fn details_url(&self, video: &str) -> Option<String> {
        let id = plain(video.rsplit('/').next()?)?;
        Some(format!("https://api.dailymotion.com/video/{id}?fields=title,duration,owner.screenname,thumbnail_240_url"))
    }
    fn read_details(&self, answer: &[u8]) -> Option<Details> {
        let v: serde_json::Value = serde_json::from_slice(answer).ok()?;
        Some(Details {
            title: text(&v["title"]),
            author: text(&v["owner.screenname"]),
            seconds: v["duration"].as_u64(),
            thumbnail: picture(&v["thumbnail_240_url"], &["dmcdn.net"]),
        })
    }
}
