use crate::{
    Container, Entry, MAX_SEGMENTS, Menu, Pick, Refusal, Segment, Track, best, join, only_sound, protection_of,
    unrecognised,
};
use m3u8_rs::{AlternativeMedia, AlternativeMediaType, MasterPlaylist, Playlist};
use udm_core::policy::{Protection, Reason};
use url::Url;

#[derive(Debug, PartialEq, Eq)]
pub enum Hls {
    /// A list of qualities. Fetch `main`, and `audio` if sound is separate.
    Choice {
        main: Url,
        audio: Option<Url>,
        subtitle: Option<Url>,
    },
    Media(Track),
}

/// Checks every line before parsing, so nothing depends on how the parser
/// treats tags that it does not know.
fn check_protection(text: &str) -> Result<(), Refusal> {
    for line in text.lines().map(str::trim) {
        let upper = line.to_ascii_uppercase();
        if upper.starts_with("#EXT-X-SESSION-KEY") || upper.starts_with("#EXT-X-KEY") {
            if upper.split([':', ',']).any(|a| a.trim() == "METHOD=NONE") && upper.starts_with("#EXT-X-KEY") {
                continue;
            }
            let found = protection_of(line);
            let system = found != Protection::Unknown
                || upper.contains("KEYFORMAT=") && !upper.contains("KEYFORMAT=\"IDENTITY\"");
            return Err(if system || upper.contains("SAMPLE-AES") {
                Refusal::drm(found)
            } else {
                Refusal::new(Reason::EncryptedStream)
            });
        }
    }
    Ok(())
}

/// The video heights on offer. Empty when there is no choice. The list must
/// pass the same checks as for a download.
pub fn heights(text: &[u8], base: &Url) -> Result<Vec<u64>, Refusal> {
    Ok(menu(text, base)?.map_or(vec![], |m| crate::sorted(m.videos.iter().map(|v| v.height))))
}

/// Everything a main playlist offers. `None` for a playlist of segments.
pub fn menu(text: &[u8], base: &Url) -> Result<Option<Menu>, Refusal> {
    match parse(text)? {
        Playlist::MasterPlaylist(m) => {
            let all = entries(&m, base)?;
            if all.videos.is_empty() && all.sounds.is_empty() { Err(unrecognised()) } else { Ok(Some(all)) }
        }
        Playlist::MediaPlaylist(_) => read(text, base, &Pick::default()).map(|_| None),
    }
}

fn parse(text: &[u8]) -> Result<Playlist, Refusal> {
    let s = std::str::from_utf8(text).map_err(|_| unrecognised())?;
    if !s.trim_start_matches('\u{feff}').trim_start().starts_with("#EXTM3U") {
        return Err(unrecognised());
    }
    check_protection(s)?;
    m3u8_rs::parse_playlist_res(text).map_err(|_| unrecognised())
}

/// The same track has the same id in every quality group.
fn track_id(kind: char, a: &AlternativeMedia) -> String {
    format!("{kind}-{}-{}", a.language.as_deref().unwrap_or_default(), a.name).chars().take(100).collect()
}
fn group<'a>(m: &'a MasterPlaylist, kind: AlternativeMediaType, id: &str) -> Vec<&'a AlternativeMedia> {
    let mut all: Vec<_> = m.alternatives.iter().filter(|a| a.media_type == kind && a.group_id == id).collect();
    all.sort_by_key(|a| (!a.default, !a.autoselect));
    all
}

fn entries(m: &MasterPlaylist, base: &Url) -> Result<Menu, Refusal> {
    let mut menu = Menu::default();
    let mut groups = vec![];
    for (i, v) in m.variants.iter().enumerate().filter(|(_, v)| !v.is_i_frame) {
        let codecs = v.codecs.clone().unwrap_or_default();
        let sound_only = v.resolution.is_none() && only_sound(&codecs);
        let height = v.resolution.map_or(0, |r| r.height);
        // Without an address, the sound is already inside the video.
        let sound = v.audio.as_ref().and_then(|g| {
            let first = group(m, AlternativeMediaType::Audio, g).into_iter().next()?;
            first.uri.is_some().then(|| track_id('s', first))
        });
        let entry = Entry {
            id: format!("{}{i}-{height}-{}", if sound_only { 's' } else { 'v' }, v.bandwidth),
            width: v.resolution.map_or(0, |r| r.width),
            height,
            fps: v.frame_rate,
            bandwidth: v.average_bandwidth.unwrap_or(v.bandwidth),
            codecs,
            language: None,
            name: None,
            url: Some(join(base, &v.uri)?),
            container: None,
            sound,
        };
        if sound_only {
            menu.sounds.push(entry);
        } else {
            groups.push((height, v.bandwidth, v.audio.clone()));
            menu.videos.push(entry);
        }
    }
    // Sound alone comes from the group of the best video.
    groups.sort_by_key(|g| std::cmp::Reverse((g.0, g.1)));
    let mut order: Vec<&AlternativeMedia> = vec![];
    for (_, _, g) in &groups {
        order.extend(g.iter().flat_map(|g| group(m, AlternativeMediaType::Audio, g)));
    }
    order.extend(m.alternatives.iter().filter(|a| a.media_type == AlternativeMediaType::Subtitles));
    for a in order {
        let Some(uri) = &a.uri else { continue };
        let (kind, list) = match a.media_type {
            AlternativeMediaType::Audio => ('s', &mut menu.sounds),
            _ => ('t', &mut menu.subtitles),
        };
        let id = track_id(kind, a);
        if list.iter().any(|e| e.id == id) {
            continue;
        }
        list.push(Entry {
            id,
            width: 0,
            height: 0,
            fps: None,
            bandwidth: 0,
            codecs: String::new(),
            language: a.language.clone(),
            name: Some(a.name.clone()),
            url: Some(join(base, uri)?),
            container: None,
            sound: None,
        });
    }
    Ok(menu)
}

pub fn read(text: &[u8], base: &Url, pick: &Pick) -> Result<Hls, Refusal> {
    match parse(text)? {
        Playlist::MasterPlaylist(m) => {
            let menu = entries(&m, base)?;
            let find = |list: &[Entry], id: &Option<String>| {
                list.iter().find(|e| Some(&e.id) == id.as_ref()).and_then(|e| e.url.clone())
            };
            let subtitle = find(&menu.subtitles, &pick.subtitle);
            if pick.sound_only()
                && let Some(main) = find(&menu.sounds, &pick.sound)
            {
                return Ok(Hls::Choice { main, audio: None, subtitle });
            }
            let video = best(&menu.videos, pick).or_else(|| best(&menu.sounds, pick)).ok_or_else(unrecognised)?;
            let main = video.url.clone().ok_or_else(unrecognised)?;
            // The picked language, from the group that belongs to this quality.
            let own =
                m.variants.iter().find(|v| join(base, &v.uri).as_ref() == Ok(&main)).and_then(|v| v.audio.as_ref());
            let tracks = own.map_or(vec![], |g| group(&m, AlternativeMediaType::Audio, g));
            let picked = tracks.iter().find(|a| pick.sound.as_ref() == Some(&track_id('s', a)));
            let audio = picked.or(tracks.first()).and_then(|a| a.uri.as_ref());
            let audio = audio.map(|a| join(base, a)).transpose()?.filter(|a| *a != main);
            Ok(Hls::Choice { main, audio, subtitle })
        }
        Playlist::MediaPlaylist(p) => {
            if !p.end_list {
                return Err(Refusal::new(Reason::LiveStream));
            }
            if p.segments.is_empty() || p.segments.len() > MAX_SEGMENTS || p.i_frames_only {
                return Err(unrecognised());
            }
            let mut init: Option<Segment> = None;
            let mut segments: Vec<Segment> = Vec::with_capacity(p.segments.len());
            for (i, s) in p.segments.iter().enumerate() {
                if let Some(map) = &s.map {
                    let range = map.byte_range.as_ref().map(|r| (r.offset.unwrap_or(0), r.length));
                    let new = Segment { url: join(base, &map.uri)?, range };
                    match &init {
                        None if i == 0 => init = Some(new),
                        Some(old) if *old == new => {}
                        // Joining parts with different headers gives a broken file.
                        _ => return Err(Refusal::new(Reason::UnsupportedFormat)),
                    }
                }
                let url = join(base, &s.uri)?;
                let range = match &s.byte_range {
                    None => None,
                    Some(r) => {
                        let follows =
                            segments.last().filter(|p| p.url == url).and_then(|p| p.range).map(|(a, n)| a + n);
                        Some((r.offset.or(follows).ok_or_else(unrecognised)?, r.length))
                    }
                };
                segments.push(Segment { url, range });
            }
            let millis = (p.segments.iter().map(|s| f64::from(s.duration)).sum::<f64>() * 1000.0) as u64;
            let path = segments[0].url.path().to_ascii_lowercase();
            let container = if init.is_some() {
                Container::Mp4
            } else if [".aac", ".mp3", ".ac3"].iter().any(|e| path.ends_with(e)) {
                Container::Audio
            } else {
                Container::Ts
            };
            Ok(Hls::Media(Track { init, segments, container, millis: Some(millis) }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn go(body: &str) -> Result<Hls, Refusal> {
        read(
            format!("#EXTM3U\n{body}").as_bytes(),
            &Url::parse("https://a.b/v/list.m3u8?t=1").unwrap(),
            &Pick::up_to(Some(720)),
        )
    }
    fn why(body: &str) -> Reason {
        go(body).unwrap_err().reason
    }
    const VOD: &str = "#EXT-X-TARGETDURATION:4\n#EXTINF:4,\n1.ts\n#EXTINF:4,\n/x/2.ts\n#EXT-X-ENDLIST\n";

    #[test]
    fn reads_finished_media() {
        let Hls::Media(t) = go(VOD).unwrap() else { panic!() };
        assert_eq!(
            t.segments.iter().map(|s| s.url.as_str()).collect::<Vec<_>>(),
            ["https://a.b/v/1.ts", "https://a.b/x/2.ts"]
        );
        assert_eq!(t.container, Container::Ts);
        assert!(go(&format!("#EXT-X-KEY:METHOD=NONE\n{VOD}")).is_ok());
    }

    #[test]
    fn refuses_every_kind_of_key() {
        assert_eq!(why(&format!("#EXT-X-KEY:METHOD=AES-128,URI=\"k\"\n{VOD}")), Reason::EncryptedStream);
        assert_eq!(why(&format!("#EXT-X-KEY:METHOD=NEW-THING,URI=\"k\"\n{VOD}")), Reason::EncryptedStream);
        assert_eq!(why(&format!("#EXT-X-KEY:URI=\"METHOD=NONE\"\n{VOD}")), Reason::EncryptedStream);
        for (format, want) in [
            ("com.apple.streamingkeydelivery", Protection::Fairplay),
            ("urn:uuid:edef8ba9-79d6-4ace-a3c8-27dcd51d21ed", Protection::Widevine),
            ("com.microsoft.playready", Protection::Playready),
            ("something.else", Protection::Unknown),
        ] {
            let r = go(&format!("#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"x\",KEYFORMAT=\"{format}\"\n{VOD}")).unwrap_err();
            assert_eq!((r.reason, r.protection), (Reason::DrmProtected, Some(want)));
        }
        let late = VOD.replace("#EXTINF:4,\n/x", "#EXT-X-KEY:METHOD=AES-128,URI=\"k\"\n#EXTINF:4,\n/x");
        assert_eq!(why(&late), Reason::EncryptedStream);
        assert_eq!(
            why("#EXT-X-SESSION-KEY:METHOD=AES-128,URI=\"k\"\n#EXT-X-STREAM-INF:BANDWIDTH=1\na.m3u8\n"),
            Reason::EncryptedStream
        );
    }

    #[test]
    fn refuses_live_and_unknown() {
        assert_eq!(why(&VOD.replace("#EXT-X-ENDLIST\n", "")), Reason::LiveStream);
        assert_eq!(
            read(b"<html>", &Url::parse("https://a.b/").unwrap(), &Pick::default()).unwrap_err().reason,
            Reason::UnrecognisedManifest
        );
        assert_eq!(why(&VOD.replace("1.ts", "file:///etc/passwd")), Reason::UnrecognisedManifest);
        let two = "#EXT-X-TARGETDURATION:4\n#EXT-X-MAP:URI=\"a.mp4\"\n#EXTINF:4,\n1.m4s\n#EXT-X-MAP:URI=\"b.mp4\"\n#EXTINF:4,\n2.m4s\n#EXT-X-ENDLIST\n";
        assert_eq!(why(two), Reason::UnsupportedFormat);
    }

    #[test]
    fn picks_quality_and_separate_sound() {
        let m = "#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"s\",NAME=\"fr\",URI=\"fr.m3u8\"\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"s\",NAME=\"en\",DEFAULT=YES,AUTOSELECT=YES,URI=\"en.m3u8\"\n\
            #EXT-X-STREAM-INF:BANDWIDTH=9,RESOLUTION=1920x1080,AUDIO=\"s\"\nhi.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=5,RESOLUTION=1280x720,AUDIO=\"s\"\nmid.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=1,RESOLUTION=640x360\nlow.m3u8\n";
        let Hls::Choice { main, audio, .. } = go(m).unwrap() else { panic!() };
        assert_eq!((main.as_str(), audio.unwrap().as_str()), ("https://a.b/v/mid.m3u8", "https://a.b/v/en.m3u8"));
        let base = Url::parse("https://a.b/v/list.m3u8").unwrap();
        assert_eq!(heights(format!("#EXTM3U\n{m}").as_bytes(), &base).unwrap(), [1080, 720, 360]);
        assert_eq!(heights(format!("#EXTM3U\n{VOD}").as_bytes(), &base).unwrap(), [0u64; 0]);
        let locked = format!("#EXTM3U\n#EXT-X-SESSION-KEY:METHOD=AES-128,URI=\"k\"\n{m}");
        assert_eq!(heights(locked.as_bytes(), &base).unwrap_err().reason, Reason::EncryptedStream);
    }

    #[test]
    fn lists_and_finds_every_track() {
        let m = "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"lo\",LANGUAGE=\"en\",NAME=\"English\",DEFAULT=YES,URI=\"en-lo.m3u8\"\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"lo\",LANGUAGE=\"fr\",NAME=\"French\",URI=\"fr-lo.m3u8\"\n\
            #EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"hi\",LANGUAGE=\"en\",NAME=\"English\",DEFAULT=YES,URI=\"en-hi.m3u8\"\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"hi\",LANGUAGE=\"fr\",NAME=\"French\",URI=\"fr-hi.m3u8\"\n\
            #EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID=\"t\",LANGUAGE=\"de\",NAME=\"German\",URI=\"de.m3u8\"\n#EXT-X-MEDIA:TYPE=CLOSED-CAPTIONS,GROUP-ID=\"c\",NAME=\"cc\",INSTREAM-ID=\"CC1\"\n\
            #EXT-X-STREAM-INF:BANDWIDTH=9,AVERAGE-BANDWIDTH=8,CODECS=\"avc1.64001f,mp4a.40.2\",RESOLUTION=1280x720,AUDIO=\"hi\",SUBTITLES=\"t\"\nhi.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=3,RESOLUTION=640x360,AUDIO=\"lo\"\nlo.m3u8\n\
            #EXT-X-STREAM-INF:BANDWIDTH=1,CODECS=\"mp4a.40.2\"\nradio.m3u8\n";
        let base = Url::parse("https://a.b/").unwrap();
        let all = menu(m.as_bytes(), &base).unwrap().unwrap();
        let ids = |l: &[Entry]| l.iter().map(|e| e.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&all.videos), ["v0-720-9", "v1-360-3"]);
        assert_eq!(ids(&all.sounds), ["s2-0-1", "s-en-English", "s-fr-French"]);
        assert_eq!((ids(&all.subtitles), all.videos[0].bandwidth), (vec!["t-de-German".to_string()], 8));
        let go = |video: Option<&str>, sound: Option<&str>, subtitle: Option<&str>| {
            let own = |s: Option<&str>| s.map(String::from);
            let pick = Pick { video: own(video), sound: own(sound), subtitle: own(subtitle), max_height: Some(360) };
            let Hls::Choice { main, audio, subtitle } = read(m.as_bytes(), &base, &pick).unwrap() else { panic!() };
            [Some(main), audio, subtitle].map(|u| u.map(|u| u.path()[1..].to_string()).unwrap_or_default())
        };
        assert_eq!(
            go(Some("v0-720-9"), Some("s-fr-French"), Some("t-de-German")),
            ["hi.m3u8", "fr-hi.m3u8", "de.m3u8"]
        );
        assert_eq!(go(Some("v1-360-3"), Some("s-fr-French"), None), ["lo.m3u8", "fr-lo.m3u8", ""]);
        assert_eq!(go(None, Some("s-fr-French"), None), ["fr-hi.m3u8", "", ""]);
        assert_eq!(go(None, Some("s2-0-1"), None), ["radio.m3u8", "", ""]);
        // A quality that is gone falls back to the height limit.
        assert_eq!(go(Some("v7-1080-99"), None, None), ["lo.m3u8", "en-lo.m3u8", ""]);
    }

    #[test]
    fn byte_ranges_continue() {
        let p = "#EXT-X-TARGETDURATION:4\n#EXTINF:4,\n#EXT-X-BYTERANGE:100@50\na.ts\n#EXTINF:4,\n#EXT-X-BYTERANGE:30\na.ts\n#EXT-X-ENDLIST\n";
        let Hls::Media(t) = go(p).unwrap() else { panic!() };
        assert_eq!(t.segments.iter().map(|s| s.range).collect::<Vec<_>>(), [Some((50, 100)), Some((150, 30))]);
    }
}
