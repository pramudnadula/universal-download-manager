use crate::{Container, MAX_SEGMENTS, Refusal, Segment, Track, join, protection_of, unrecognised};
use m3u8_rs::{AlternativeMediaType, Playlist};
use udm_core::policy::{Protection, Reason};
use url::Url;

#[derive(Debug, PartialEq, Eq)]
pub enum Hls {
    /// A list of qualities. Fetch `main`, and `audio` if sound is separate.
    Choice {
        main: Url,
        audio: Option<Url>,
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
    read(text, base, None)?;
    Ok(match m3u8_rs::parse_playlist_res(text).map_err(|_| unrecognised())? {
        Playlist::MasterPlaylist(m) => {
            crate::sorted(m.variants.iter().filter(|v| !v.is_i_frame).filter_map(|v| v.resolution).map(|r| r.height))
        }
        Playlist::MediaPlaylist(_) => vec![],
    })
}

pub fn read(text: &[u8], base: &Url, max_height: Option<u64>) -> Result<Hls, Refusal> {
    let s = std::str::from_utf8(text).map_err(|_| unrecognised())?;
    if !s.trim_start_matches('\u{feff}').trim_start().starts_with("#EXTM3U") {
        return Err(unrecognised());
    }
    check_protection(s)?;
    match m3u8_rs::parse_playlist_res(text).map_err(|_| unrecognised())? {
        Playlist::MasterPlaylist(m) => {
            let height = |v: &m3u8_rs::VariantStream| v.resolution.map_or(0, |r| r.height);
            let all: Vec<_> = m.variants.iter().filter(|v| !v.is_i_frame).collect();
            let fits = |v: &&&m3u8_rs::VariantStream| max_height.is_none_or(|max| height(v) <= max);
            let best = all
                .iter()
                .filter(fits)
                .max_by_key(|v| (height(v), v.bandwidth))
                .or_else(|| all.iter().min_by_key(|v| (height(v), v.bandwidth)))
                .ok_or_else(unrecognised)?;
            let audio = best.audio.as_ref().and_then(|group| {
                let mut tracks: Vec<_> = m
                    .alternatives
                    .iter()
                    .filter(|a| a.media_type == AlternativeMediaType::Audio && &a.group_id == group)
                    .collect();
                tracks.sort_by_key(|a| (!a.default, !a.autoselect));
                // Without an address, the sound is already inside the video.
                tracks.first().and_then(|a| a.uri.clone())
            });
            let main = join(base, &best.uri)?;
            let audio = audio.map(|a| join(base, &a)).transpose()?.filter(|a| *a != main);
            Ok(Hls::Choice { main, audio })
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
            let path = segments[0].url.path().to_ascii_lowercase();
            let container = if init.is_some() {
                Container::Mp4
            } else if [".aac", ".mp3", ".ac3"].iter().any(|e| path.ends_with(e)) {
                Container::Audio
            } else {
                Container::Ts
            };
            Ok(Hls::Media(Track { init, segments, container }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn go(body: &str) -> Result<Hls, Refusal> {
        read(format!("#EXTM3U\n{body}").as_bytes(), &Url::parse("https://a.b/v/list.m3u8?t=1").unwrap(), Some(720))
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
            read(b"<html>", &Url::parse("https://a.b/").unwrap(), None).unwrap_err().reason,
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
        let Hls::Choice { main, audio } = go(m).unwrap() else { panic!() };
        assert_eq!((main.as_str(), audio.unwrap().as_str()), ("https://a.b/v/mid.m3u8", "https://a.b/v/en.m3u8"));
        let base = Url::parse("https://a.b/v/list.m3u8").unwrap();
        assert_eq!(heights(format!("#EXTM3U\n{m}").as_bytes(), &base).unwrap(), [1080, 720, 360]);
        assert_eq!(heights(format!("#EXTM3U\n{VOD}").as_bytes(), &base).unwrap(), [0u64; 0]);
        let locked = format!("#EXTM3U\n#EXT-X-SESSION-KEY:METHOD=AES-128,URI=\"k\"\n{m}");
        assert_eq!(heights(locked.as_bytes(), &base).unwrap_err().reason, Reason::EncryptedStream);
    }

    #[test]
    fn byte_ranges_continue() {
        let p = "#EXT-X-TARGETDURATION:4\n#EXTINF:4,\n#EXT-X-BYTERANGE:100@50\na.ts\n#EXTINF:4,\n#EXT-X-BYTERANGE:30\na.ts\n#EXT-X-ENDLIST\n";
        let Hls::Media(t) = go(p).unwrap() else { panic!() };
        assert_eq!(t.segments.iter().map(|s| s.range).collect::<Vec<_>>(), [Some((50, 100)), Some((150, 30))]);
    }
}
