//! One module for each website. A module recognises the site's links, reads
//! details from the site's official services, and says which way of downloading
//! the site allows. Nothing here uses the network or decides alone: the answer
//! goes to the download policy.

mod platforms;

use udm_core::{
    DownloadKind,
    policy::{Candidate, looks_like_media},
};
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// The site does not let this app save its videos.
    NotAuthorised,
    Drm,
}

/// What a link of the site leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leads {
    Video,
    /// A post that may hold a video, a picture or only text.
    Post,
    Other,
}

/// A page where the site itself lets people get their files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Official {
    pub label: &'static str,
    pub url: &'static str,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Details {
    pub title: Option<String>,
    pub author: Option<String>,
    pub seconds: Option<u64>,
    pub thumbnail: Option<Url>,
}

pub trait Site: Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    /// Raise this when the site changes and the module follows.
    fn version(&self) -> u32 {
        1
    }
    /// The site's own pages. Subdomains are included.
    fn hosts(&self) -> &'static [&'static str];
    /// Servers that carry the site's media. Subdomains are included.
    fn media_hosts(&self) -> &'static [&'static str] {
        &[]
    }
    fn access(&self) -> Access {
        Access::NotAuthorised
    }
    /// Why the app does not save videos from here, for the user.
    fn message(&self) -> &'static str;
    fn official(&self) -> Option<Official> {
        None
    }
    /// How people get the file in a way that the site offers, if we found one.
    fn official_way(&self) -> Option<&'static str> {
        None
    }
    /// True if yt-dlp saves public videos of this site, and a real download
    /// was tested.
    fn tool(&self) -> bool {
        false
    }
    /// True if a link of the site can also be a post without a video.
    fn has_posts(&self) -> bool {
        false
    }
    fn leads(&self, url: &Url) -> Leads {
        match self.video(url) {
            None => Leads::Other,
            Some(_) if self.has_posts() => Leads::Post,
            Some(_) => Leads::Video,
        }
    }
    /// The plain link of a video page, without tracking details.
    fn video(&self, url: &Url) -> Option<String>;
    /// Media links that do not look like media files.
    fn serves_video(&self, _url: &Url) -> bool {
        false
    }
    /// An official service that describes a video without an account.
    fn details_url(&self, _video: &str) -> Option<String> {
        None
    }
    fn read_details(&self, _answer: &[u8]) -> Option<Details> {
        None
    }
}

pub fn all() -> &'static [&'static dyn Site] {
    platforms::ALL
}

pub fn by_id(id: &str) -> Option<&'static dyn Site> {
    all().iter().copied().find(|s| s.id() == id)
}

/// The website that a page belongs to.
pub fn of_page(url: &Url) -> Option<&'static dyn Site> {
    all().iter().copied().find(|s| under(url, s.hosts()))
}

/// The website that a page or a media link belongs to.
pub fn of_link(url: &Url) -> Option<&'static dyn Site> {
    of_page(url).or_else(|| all().iter().copied().find(|s| under(url, s.media_hosts())))
}

/// The website whose video this link would download, if it is one we know.
/// Other files on these sites, such as pictures, are not included.
pub fn blocks(c: &Candidate) -> Option<&'static dyn Site> {
    let url = Url::parse(&c.url).ok()?;
    let stream = c.kind != DownloadKind::File;
    let own = all().iter().copied().find(|s| {
        under(&url, s.hosts()) && s.video(&url).is_some()
            || (under(&url, s.hosts()) || under(&url, s.media_hosts()))
                && (stream || looks_like_media(&url) || s.serves_video(&url))
    });
    // Some sites keep streams on servers with changing names.
    own.or_else(|| {
        let page = Url::parse(c.page_origin.as_deref()?).ok()?;
        if stream { of_page(&page) } else { None }
    })
}

pub(crate) fn under(url: &Url, hosts: &[&str]) -> bool {
    let host = url.host_str().unwrap_or_default().trim_end_matches('.').to_ascii_lowercase();
    hosts.iter().any(|h| host == *h || host.strip_suffix(h).is_some_and(|rest| rest.ends_with('.')))
}
pub(crate) fn path(url: &Url) -> Vec<&str> {
    url.path_segments().map(|s| s.filter(|p| !p.is_empty()).collect()).unwrap_or_default()
}
pub(crate) fn query(url: &Url, name: &str) -> Option<String> {
    url.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned())
}
/// Ids go into new links, so only plain letters, digits, `_` and `-` pass.
pub(crate) fn plain(id: &str) -> Option<&str> {
    let ok = !id.is_empty() && id.len() <= 100 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b));
    ok.then_some(id)
}
pub(crate) fn digits(id: &str) -> Option<&str> {
    plain(id).filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
}
pub(crate) fn ask(service: &str, video: &str) -> Option<String> {
    Url::parse_with_params(service, [("url", video)]).ok().map(Into::into)
}

/// Reads an oEmbed answer. Its text and links are not trusted.
pub(crate) fn oembed(answer: &[u8], pictures: &[&str]) -> Option<Details> {
    let v: serde_json::Value = serde_json::from_slice(answer).ok()?;
    Some(Details {
        title: text(&v["title"]),
        author: text(&v["author_name"]),
        seconds: v["duration"].as_u64(),
        thumbnail: picture(&v["thumbnail_url"], pictures),
    })
}
pub(crate) fn text(v: &serde_json::Value) -> Option<String> {
    let s: String = v.as_str()?.chars().filter(|c| !c.is_control()).take(200).collect();
    let s = s.trim();
    (!s.is_empty()).then(|| s.into())
}
pub(crate) fn picture(v: &serde_json::Value, hosts: &[&str]) -> Option<Url> {
    Url::parse(v.as_str()?).ok().filter(|u| u.scheme() == "https" && under(u, hosts))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video(link: &str) -> Option<(&'static str, String)> {
        let url = Url::parse(link).unwrap();
        of_page(&url).and_then(|s| Some((s.id(), s.video(&url)?)))
    }
    fn blocked(link: &str, kind: DownloadKind, page: Option<&str>) -> Option<&'static str> {
        blocks(&Candidate {
            url: link.into(),
            kind,
            page_origin: page.map(Into::into),
            suggested_name: None,
            title: None,
            encrypted_media_seen: false,
        })
        .map(|s| s.id())
    }

    #[test]
    fn recognises_videos_and_drops_tracking() {
        for (link, site, want) in [
            (
                "https://m.youtube.com/watch?v=aqz-KE-bpKQ&list=x&si=me",
                "youtube",
                "https://www.youtube.com/watch?v=aqz-KE-bpKQ",
            ),
            ("https://youtu.be/aqz-KE-bpKQ?si=me", "youtube", "https://www.youtube.com/watch?v=aqz-KE-bpKQ"),
            ("https://www.youtube.com/shorts/aqz-KE-bpKQ", "youtube", "https://www.youtube.com/watch?v=aqz-KE-bpKQ"),
            (
                "https://www.youtube-nocookie.com/embed/aqz-KE-bpKQ",
                "youtube",
                "https://www.youtube.com/watch?v=aqz-KE-bpKQ",
            ),
            ("https://vimeo.com/1084537?share=copy", "vimeo", "https://vimeo.com/1084537"),
            ("https://vimeo.com/channels/staffpicks/1084537", "vimeo", "https://vimeo.com/1084537"),
            ("https://player.vimeo.com/video/1084537?h=abc1", "vimeo", "https://vimeo.com/1084537/abc1"),
            ("https://dai.ly/x84sh87", "dailymotion", "https://www.dailymotion.com/video/x84sh87"),
            (
                "https://geo.dailymotion.com/player/x1.html?video=x84sh87",
                "dailymotion",
                "https://www.dailymotion.com/video/x84sh87",
            ),
            ("https://www.facebook.com/page/videos/a-title/123/", "facebook", "https://www.facebook.com/watch/?v=123"),
            ("https://www.instagram.com/user/reel/Cabc_-1/", "instagram", "https://www.instagram.com/p/Cabc_-1/"),
            ("https://www.tiktok.com/@a.b/video/67?x=1", "tiktok", "https://www.tiktok.com/@a.b/video/67"),
            ("https://twitter.com/a/status/46/video/1?s=20", "x", "https://x.com/a/status/46"),
            ("https://www.twitch.tv/videos/123?t=1h", "twitch", "https://www.twitch.tv/videos/123"),
            ("https://www.twitch.tv/me/clip/Funny-Clip_1", "twitch", "https://clips.twitch.tv/Funny-Clip_1"),
            ("https://old.reddit.com/r/videos/comments/1abc/title/", "reddit", "https://www.reddit.com/comments/1abc"),
            ("https://www.netflix.com/gb/title/81", "netflix", "https://www.netflix.com/title/81"),
            ("https://www.netflix.com/watch/81?trackId=2", "netflix", "https://www.netflix.com/title/81"),
        ] {
            assert_eq!(video(link), Some((site, want.into())), "{link}");
        }
        for other in [
            "https://www.youtube.com/about",
            "https://www.youtube.com/watch?v=../../etc",
            "https://youtube.com.example.com/watch?v=aqz-KE-bpKQ",
            "https://notvimeo.com/1084537",
            "https://vimeo.com/features",
            "https://x.com/a",
        ] {
            assert_eq!(video(other), None, "{other}");
        }
    }

    #[test]
    fn blocks_videos_but_not_other_files() {
        use DownloadKind::*;
        for (link, kind, page, site) in [
            ("https://www.youtube.com/watch?v=aqz-KE-bpKQ", File, None, "youtube"),
            ("https://rr1---sn-x.googlevideo.com/videoplayback?id=1", File, None, "youtube"),
            ("https://vod-adaptive-ak.vimeocdn.com/a/playlist.m3u8", Hls, None, "vimeo"),
            ("https://www.dailymotion.com/cdn/manifest/video/x1.m3u8", Hls, None, "dailymotion"),
            ("https://video.xx.fbcdn.net/v/a.mp4?x=1", File, None, "facebook"),
            ("https://scontent.cdninstagram.com/v/a.mp4", File, None, "instagram"),
            ("https://v16-webapp-prime.tiktok.com/video/tos/a/b/", File, None, "tiktok"),
            ("https://video.twimg.com/ext_tw_video/1/a.mp4?tag=12", File, Some("https://news.example.com"), "x"),
            ("https://d1.cloudfront.net/a/index-dvr.m3u8", Hls, Some("https://www.twitch.tv"), "twitch"),
            ("https://v.redd.it/abc/DASHPlaylist.mpd", Dash, None, "reddit"),
        ] {
            assert_eq!(blocked(link, kind, page), Some(site), "{link}");
        }
        for (link, kind, page) in [
            ("https://pbs.twimg.com/media/a.jpg", File, Some("https://x.com")),
            ("https://i.redd.it/a.png", File, None),
            ("https://example.com/a.zip", File, Some("https://www.reddit.com")),
            ("https://example.com/talk.mp4", File, Some("https://www.reddit.com")),
            ("https://example.com/a.m3u8", Hls, Some("https://example.com")),
            ("https://p16-sign.tiktokcdn.com/a~tplv.jpeg", File, None),
        ] {
            assert_eq!(blocked(link, kind, page), None, "{link}");
        }
    }

    #[test]
    fn reads_details_and_trusts_only_the_sites_pictures() {
        let read = |id: &str, json: &str| by_id(id).unwrap().read_details(json.as_bytes());
        let d = read(
            "youtube",
            r#"{"title":" A\u0007 b ","author_name":"Me","thumbnail_url":"https://i.ytimg.com/vi/1/hqdefault.jpg"}"#,
        )
        .unwrap();
        assert_eq!((d.title.as_deref(), d.author.as_deref(), d.seconds), (Some("A b"), Some("Me"), None));
        assert!(d.thumbnail.is_some());
        let d = read("vimeo", r#"{"title":"x","duration":597,"thumbnail_url":"https://evil.example/i.vimeocdn.com"}"#);
        assert_eq!(d, Some(Details { title: Some("x".into()), seconds: Some(597), ..Default::default() }));
        let d = read(
            "dailymotion",
            r#"{"title":"t","duration":9,"owner.screenname":"o","thumbnail_240_url":"http://s2.dmcdn.net/v/a"}"#,
        )
        .unwrap();
        assert_eq!((d.author.as_deref(), d.seconds, d.thumbnail), (Some("o"), Some(9), None));
        assert_eq!(read("tiktok", "<html>"), None);
        assert_eq!(read("reddit", "{}"), None);
        let long = format!(r#"{{"title":"{}"}}"#, "x".repeat(5000));
        assert_eq!(read("x", &long).unwrap().title.unwrap().len(), 200);
    }

    #[test]
    fn tells_videos_from_posts_and_other_pages() {
        for (link, want) in [
            ("https://www.youtube.com/watch?v=aqz-KE-bpKQ", Leads::Video),
            ("https://www.youtube.com/", Leads::Other),
            ("https://x.com/jack/status/20", Leads::Post),
            ("https://www.reddit.com/r/videos/comments/6rrwyj/a/", Leads::Post),
            ("https://www.instagram.com/p/fA9uwTtkSN/", Leads::Post),
            ("https://www.instagram.com/reel/Cabc_-1/", Leads::Video),
            ("https://www.twitch.tv/someone", Leads::Other),
        ] {
            let url = Url::parse(link).unwrap();
            assert_eq!(of_page(&url).unwrap().leads(&url), want, "{link}");
        }
    }

    #[test]
    fn every_module_is_complete() {
        for s in all() {
            assert_eq!(by_id(s.id()).unwrap().name(), s.name(), "ids are unique");
            assert!(s.version() > 0 && !s.hosts().is_empty() && s.message().ends_with('.'), "{}", s.id());
            assert!(s.official().is_none_or(|o| o.url.starts_with("https://") && !o.label.is_empty()));
            if let Some(u) = s.details_url("https://a.b/?x=1&y=2") {
                assert!(u.starts_with("https://") && !u.contains("&y=2"), "the link is escaped: {u}");
            }
        }
        // The extension uses this list to hide its button, and cannot ask the
        // app on every page.
        let list: serde_json::Value =
            serde_json::from_str(include_str!("../../../apps/extension/lib/sites.json")).unwrap();
        let want: Vec<_> = all()
            .iter()
            .map(|s| {
                serde_json::json!({"name": s.name(), "drm": s.access() == Access::Drm, "tool": s.tool(), "hosts": s.hosts(), "media": s.media_hosts()})
            })
            .collect();
        assert_eq!(list, serde_json::json!(want), "{}", serde_json::to_string_pretty(&want).unwrap());
    }
}
