use udm_core::{
    DownloadKind,
    policy::{Candidate, Reason},
};
use udm_engine::Tuning;
use udm_service::{AddOptions, Added, LinkKind, Lookup, Service, Store};

fn open(dir: &std::path::Path) -> Service {
    Service::start(Store::open(&dir.join("a.db")).unwrap(), &dir.join("dl"), Tuning::default()).unwrap()
}
fn candidate(url: &str, page: Option<&str>) -> Candidate {
    Candidate {
        url: url.into(),
        kind: DownloadKind::File,
        page_origin: page.map(Into::into),
        suggested_name: None,
        title: None,
        encrypted_media_seen: false,
    }
}

#[tokio::test]
async fn videos_of_known_sites_are_refused_unless_the_site_offers_them() {
    let dir = tempfile::tempdir().unwrap();
    let s = open(dir.path());
    let add = |url: &str, page: Option<&str>, offered_by_site: bool| {
        let o = AddOptions { offered_by_site, start_paused: true, ..Default::default() };
        s.add(candidate(url, page), o).unwrap()
    };
    for (url, page) in [
        ("https://www.youtube.com/watch?v=aqz-KE-bpKQ", None),
        ("https://vod.vimeocdn.com/a/b.mp4", None),
        ("https://d1.example.net/live.m3u8", Some("https://www.twitch.tv")),
    ] {
        let Added::NotAllowed { verdict } = add(url, page, false) else { panic!("{url}") };
        assert_eq!(verdict.reason, Reason::SiteNotAuthorised);
        assert_ne!(verdict.message, Reason::SiteNotAuthorised.message(), "the message is about this site");
    }
    assert!(s.list().unwrap().is_empty());
    let Added::NotAllowed { verdict } = add("https://www.netflix.com/watch/1", None, true) else { panic!() };
    assert_eq!(verdict.reason, Reason::DrmProtected, "DRM is refused in every case");

    let Added::Accepted { id } = add("https://vod.vimeocdn.com/a/b.mp4", None, true) else { panic!() };
    let Added::NotAllowed { verdict } = s.replace_link(id, "https://v.redd.it/a/b.mp4", false).unwrap() else {
        panic!()
    };
    assert_eq!(verdict.reason, Reason::SiteNotAuthorised);
    assert!(matches!(add("https://i.redd.it/a.png", None, false), Added::Accepted { .. }));
}

#[tokio::test]
async fn unknown_pages_have_no_description() {
    let dir = tempfile::tempdir().unwrap();
    let s = open(dir.path());
    assert!(s.describe_site("https://example.com/watch?v=1", 1000).await.is_none());
    assert!(s.describe_site("file:///etc/passwd", 1000).await.is_none());
    let x = s.describe_site("https://video.twimg.com/a.mp4", 1000).await.unwrap();
    assert!(x.site == "x" && x.title.is_none(), "a media link names its website");
    let netflix = s.describe_site("https://www.netflix.com/watch/1", 1000).await.unwrap();
    assert!(netflix.drm && netflix.title.is_none());
    for (url, link, lookup) in [
        ("https://www.youtube.com/", LinkKind::Other, Lookup::NotAsked),
        ("https://www.facebook.com/watch/?v=1", LinkKind::Video, Lookup::NoService),
        ("https://www.reddit.com/r/a/comments/1abc/b/", LinkKind::Post, Lookup::NoService),
    ] {
        let i = s.describe_site(url, 1000).await.unwrap();
        assert_eq!((i.link, i.lookup), (link, lookup), "{url}");
        assert!(i.lookup_text.ends_with('.') && i.title.is_none());
    }
}

/// Asks the real websites. Run it by hand:
/// `cargo test -p udm-service --test sites -- --ignored --nocapture`.
#[tokio::test]
#[ignore = "uses the internet"]
async fn official_services_describe_videos() {
    let dir = tempfile::tempdir().unwrap();
    let s = open(dir.path());
    for (url, title) in [
        ("https://youtu.be/aqz-KE-bpKQ", "Big Buck Bunny"),
        ("https://vimeo.com/1084537", "Big Buck Bunny"),
        ("https://www.dailymotion.com/video/x84sh87", "Dailymotion demo video"),
    ] {
        let i = s.describe_site(url, 40 << 10).await.unwrap();
        println!("{url}: {:?} {:?} {:?}s", i.title, i.author, i.seconds);
        assert!(i.title.as_deref().unwrap().contains(title), "{url}");
        assert!(i.thumbnail.as_deref().unwrap().starts_with("data:image/"), "{url}");
        assert_eq!(i.lookup, Lookup::Found, "{url}");
    }
    for (url, want) in [
        ("https://www.youtube.com/watch?v=aaaaaaaaaaa", Lookup::Refused),
        ("https://vimeo.com/1", Lookup::Refused),
        ("https://www.dailymotion.com/video/x00000000", Lookup::Refused),
        ("https://x.com/jack/status/20", Lookup::Partly),
        ("https://x.com/jack/status/2", Lookup::Refused),
        // TikTok also answers for videos that do not exist.
        ("https://www.tiktok.com/@scout2015/video/6718335390845095173", Lookup::Empty),
        ("https://www.tiktok.com/@scout2015/video/1", Lookup::Empty),
    ] {
        let i = s.describe_site(url, 40 << 10).await.unwrap();
        println!("{url}: {:?} {}", i.lookup, i.lookup_text);
        assert_eq!(i.lookup, want, "{url}");
    }
}
