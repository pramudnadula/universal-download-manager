use crate::{Details, Official, Site, ask, digits, oembed, path, plain, query};
use url::Url;

pub struct Vimeo;

impl Site for Vimeo {
    fn id(&self) -> &'static str {
        "vimeo"
    }
    fn name(&self) -> &'static str {
        "Vimeo"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["vimeo.com"]
    }
    fn media_hosts(&self) -> &'static [&'static str] {
        &["vimeocdn.com"]
    }
    fn message(&self) -> &'static str {
        "Vimeo gives other apps only the videos in your own account, and this app cannot connect to it yet. If the owner allows downloads, use the Download button on the Vimeo page."
    }
    fn official(&self) -> Option<Official> {
        Some(Official { label: "Open your Vimeo videos", url: "https://vimeo.com/manage/videos" })
    }
    fn official_way(&self) -> Option<&'static str> {
        Some("The Download button on the video's page, if its owner allows it.")
    }
    fn video(&self, url: &Url) -> Option<String> {
        let p = path(url);
        let at = p.iter().position(|s| digits(s).is_some())?;
        if at > 0 && !matches!(p[0], "video" | "channels" | "groups" | "showcase" | "album" | "ondemand") {
            return None;
        }
        // A showcase has a number of its own before the video's number.
        let at = p.iter().position(|s| *s == "video").map_or(at, |v| v + 1);
        let id = digits(p.get(at)?)?;
        // Unlisted videos need this second part.
        let key = p.get(at + 1).map(|s| s.to_string()).or_else(|| query(url, "h"));
        Some(match key.as_deref().and_then(plain) {
            Some(key) => format!("https://vimeo.com/{id}/{key}"),
            None => format!("https://vimeo.com/{id}"),
        })
    }
    fn details_url(&self, video: &str) -> Option<String> {
        ask("https://vimeo.com/api/oembed.json?width=320", video)
    }
    fn read_details(&self, answer: &[u8]) -> Option<Details> {
        oembed(answer, &["vimeocdn.com"])
    }
}
