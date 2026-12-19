//! Turns yt-dlp's long list of formats into a short list of real choices.

use super::failed;
use crate::{Choice, Found, Result, ServiceError, options};
use serde_json::Value;
use udm_core::{
    DownloadKind,
    policy::{Protection, Reason},
};
use udm_media::{Pick, Refusal};

#[derive(Debug, Clone, PartialEq)]
enum Codec {
    /// The format has no such track.
    Absent,
    Unknown,
    Is(String),
}
impl Codec {
    fn read(v: &Value) -> Self {
        match v.as_str() {
            None => Self::Unknown,
            Some("none") => Self::Absent,
            Some(c) => Self::Is(c.to_ascii_lowercase()),
        }
    }
    fn starts(&self, all: &[&str]) -> bool {
        matches!(self, Self::Is(c) if all.iter().any(|a| c.starts_with(a)))
    }
}

#[derive(Debug, Clone)]
struct Format {
    id: String,
    ending: String,
    height: Option<u64>,
    fps: Option<u64>,
    video: Codec,
    sound: Codec,
    size: Option<u64>,
    exact: bool,
    language: Option<String>,
    /// Higher for the language the video was made in.
    original: i64,
    /// Better first choices sort higher.
    rank: (bool, bool, bool, u64),
    webm: bool,
    note: String,
}

/// One line of the list. `sound` is joined to it if it has none of its own.
struct Row {
    choice: Choice,
    webm: bool,
    needs_sound: bool,
}
pub struct Video {
    pub title: Option<String>,
    pub found: Found,
    /// The program's own answer. It is given back for the download.
    pub json: Vec<u8>,
    rows: Vec<Row>,
    heard: Vec<Format>,
}
#[derive(Debug, PartialEq)]
pub struct Plan {
    pub format: String,
    pub ending: &'static str,
    pub joined: bool,
    pub size: Option<u64>,
    pub subtitle: Option<String>,
}

/// Ids become part of a command, where other characters have a meaning.
fn plain(id: &str) -> bool {
    id.len() <= 100
        && id.starts_with(|c: char| c.is_ascii_alphanumeric())
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
}
fn refused<T>(reason: Reason, protection: Option<Protection>) -> Result<T> {
    Err(ServiceError::Refused(Refusal { reason, protection }))
}
fn count(v: &Value) -> Option<u64> {
    v.as_f64().filter(|n| *n >= 1.0).map(|n| n as u64)
}
fn text(v: &Value) -> Option<String> {
    let t: String = v.as_str()?.chars().filter(|c| !c.is_control()).take(100).collect();
    (!t.trim().is_empty()).then(|| t.trim().into())
}

fn format(f: &Value) -> Option<Format> {
    let id = f["format_id"].as_str().filter(|i| plain(i))?;
    let ending = f["ext"].as_str()?;
    let protocol = f["protocol"].as_str().unwrap_or_default();
    if ending == "mhtml" || !(protocol.starts_with("http") || protocol.starts_with("m3u8")) {
        return None;
    }
    let (video, sound) = (Codec::read(&f["vcodec"]), Codec::read(&f["acodec"]));
    let unclear = video == Codec::Unknown && sound == Codec::Unknown;
    if video == Codec::Absent && sound == Codec::Absent || unclear && matches!(ending, "m4a" | "mp3" | "opus" | "aac") {
        return None;
    }
    let size = count(&f["filesize"]);
    let note = text(&f["format_note"]).unwrap_or_default();
    let simple = !note.contains("DRC") && count(&f["audio_channels"]).is_none_or(|n| n <= 2);
    Some(Format {
        ending: ending.into(),
        height: count(&f["height"]),
        fps: count(&f["fps"]),
        // Ordinary colours first, then single files before streams in pieces.
        rank: (
            f["dynamic_range"].as_str().is_none_or(|d| d == "SDR"),
            simple,
            !protocol.starts_with("m3u8"),
            count(&f["tbr"]).or(count(&f["abr"])).unwrap_or(0),
        ),
        exact: size.is_some(),
        size: size.or(count(&f["filesize_approx"])),
        language: text(&f["language"]),
        original: f["language_preference"].as_i64().unwrap_or(-1),
        webm: ending == "webm",
        id: id.into(),
        video,
        sound,
        note,
    })
}

/// How many players can show it.
fn common(v: &Codec) -> u8 {
    if v.starts(&["avc", "h264"]) {
        4
    } else if *v == Codec::Unknown {
        3
    } else if v.starts(&["av01"]) {
        2
    } else {
        1
    }
}

impl Video {
    pub fn read(json: Vec<u8>, ffmpeg: bool) -> Result<Self> {
        let v: Value = serde_json::from_slice(&json).map_err(|_| failed("site_failed", "yt-dlp gave no answer"))?;
        if v["_type"].as_str().is_some_and(|t| t != "video") || !v["formats"].is_array() {
            return Err(failed("site_failed", "this page does not hold exactly one video"));
        }
        if matches!(v["live_status"].as_str(), Some("is_live" | "is_upcoming" | "post_live")) {
            return refused(Reason::LiveStream, None);
        }
        // Without an account such videos offer at most a preview.
        if matches!(v["availability"].as_str(), Some("premium_only" | "subscriber_only" | "needs_auth" | "private")) {
            return refused(Reason::LoginOrPaywall, None);
        }
        let all = v["formats"].as_array().map(Vec::as_slice).unwrap_or_default();
        // A value other than `false` can also be "maybe".
        let is_free = |f: &&Value| matches!(f["has_drm"], Value::Null | Value::Bool(false));
        let free: Vec<Format> = all.iter().filter(is_free).filter_map(format).collect();
        if free.is_empty() {
            return if all.iter().any(|f| !is_free(&f)) {
                refused(Reason::DrmProtected, Some(Protection::Unknown))
            } else {
                Err(failed("video_unavailable", "the video offers nothing to save"))
            };
        }
        let (mut heard, seen): (Vec<_>, Vec<_>) = free.into_iter().partition(|f| f.video == Codec::Absent);
        heard.sort_by_key(|f| std::cmp::Reverse((f.original, f.rank)));
        let mut video = Self {
            title: text_long(&v["title"]),
            found: Found {
                kind: DownloadKind::Site,
                videos: vec![],
                sounds: vec![],
                subtitles: subtitles(&v["subtitles"]),
                seconds: count(&v["duration"]),
                ffmpeg_missing: false,
            },
            json,
            rows: vec![],
            heard,
        };
        video.list(seen, ffmpeg);
        if video.rows.is_empty() && video.found.sounds.is_empty() {
            return Err(ServiceError::FfmpegMissing);
        }
        Ok(video)
    }

    /// One entry for each height, and a second one where the first needs a new
    /// player.
    fn list(&mut self, mut seen: Vec<Format>, ffmpeg: bool) {
        let before = seen.len();
        seen.retain(|f| f.sound != Codec::Absent || ffmpeg || self.heard.is_empty());
        self.found.ffmpeg_missing = seen.len() < before;
        seen.sort_by_key(|f| std::cmp::Reverse((f.height, f.rank.0, common(&f.video), f.rank.2, f.fps, f.rank.3)));
        let mut kept: Vec<Format> = vec![];
        for f in seen {
            let same: Vec<_> = kept.iter().filter(|k| k.height == f.height).collect();
            let new = match same[..] {
                [] => true,
                // Websites without heights name their qualities.
                _ if f.height.is_none() => same.len() < 5,
                [first] => common(&first.video) < 3 && !first.webm && f.webm,
                _ => false,
            };
            if new {
                kept.push(f);
            }
        }
        if kept.iter().all(|f| f.height.is_none()) {
            // yt-dlp lists the best one last.
            kept.reverse();
        }
        for f in kept {
            let needs_sound = f.sound == Codec::Absent && !self.heard.is_empty();
            let sound = if needs_sound { self.sound_for(None, f.webm) } else { None };
            let ending = ending(&f, sound);
            let size = match sound {
                Some(s) => f.size.zip(s.size).map(|(a, b)| a + b),
                None => f.size,
            };
            let choice = Choice {
                id: f.id.clone(),
                height: f.height,
                fps: f.fps,
                format: ending.into(),
                codec: codec(&f.video),
                size,
                exact: size.is_some() && f.exact && sound.is_none_or(|s| s.exact),
                language: None,
                name: f.height.is_none().then(|| name(&f)).flatten(),
            };
            self.rows.push(Row { choice, webm: f.webm, needs_sound });
        }
        let mut languages = vec![];
        for s in &self.heard {
            if languages.contains(&s.language) || languages.len() >= 30 {
                continue;
            }
            languages.push(s.language.clone());
            let Some(s) = self.sound_for(Some(&s.language), false) else { continue };
            self.found.sounds.push(Choice {
                id: s.id.clone(),
                height: None,
                fps: None,
                format: sound_ending(s).into(),
                codec: codec(&s.sound),
                size: s.size,
                exact: s.exact,
                language: s.language.clone(),
                name: None,
            });
        }
        self.found.videos = self.rows.iter().map(|r| r.choice.clone()).collect();
    }

    /// The best sound that fits into the same kind of file.
    fn sound_for(&self, language: Option<&Option<String>>, webm: bool) -> Option<&Format> {
        let first = self.heard.first()?;
        let language = language.unwrap_or(&first.language);
        let own = || self.heard.iter().filter(|s| s.language == *language);
        let fits =
            |s: &&Format| s.webm == webm && (webm || s.sound.starts(&["mp4a"]) || s.sound == Codec::Unknown && !s.webm);
        own().find(fits).or_else(|| own().next())
    }

    /// Only ids that were listed can be used.
    pub fn plan(&self, pick: &Pick) -> Result<Plan> {
        let subtitle = pick.subtitle.clone().filter(|s| self.found.subtitles.iter().any(|f| f.id == *s));
        let wanted = pick.sound.as_ref().and_then(|id| self.heard.iter().find(|s| s.id == *id));
        if pick.sound_only() || self.rows.is_empty() {
            let s = wanted.or_else(|| self.sound_for(None, false));
            let s = s.ok_or_else(|| failed("video_unavailable", "this sound is no longer offered"))?;
            return Ok(Plan { format: s.id.clone(), ending: sound_ending(s), joined: false, size: s.size, subtitle });
        }
        let fits = |r: &&Row| pick.max_height.is_none_or(|max| r.choice.height.is_none_or(|h| h <= max));
        let row = self.rows.iter().find(|r| Some(&r.choice.id) == pick.video.as_ref());
        let row = row.or_else(|| self.rows.iter().find(fits)).or(self.rows.last()).expect("the list is not empty");
        let id = &row.choice.id;
        if !row.needs_sound {
            let ending = known(&row.choice.format);
            return Ok(Plan { format: id.clone(), ending, joined: false, size: row.choice.size, subtitle });
        }
        let default = self.sound_for(None, row.webm);
        let sound = wanted.and_then(|w| self.sound_for(Some(&w.language), row.webm)).or(default).expect("it has sound");
        let picture = row.choice.size.zip(default.and_then(|d| d.size)).map(|(all, s)| all.saturating_sub(s));
        Ok(Plan {
            format: format!("{id}+{}", sound.id),
            ending: joined(row.webm, sound),
            joined: true,
            size: picture.zip(sound.size).map(|(a, b)| a + b),
            subtitle,
        })
    }
}

fn text_long(v: &Value) -> Option<String> {
    v.as_str().map(|t| t.chars().take(300).collect())
}
fn name(f: &Format) -> Option<String> {
    let short = matches!(f.id.as_str(), "sd" | "hd").then(|| f.id.to_ascii_uppercase());
    short.or_else(|| Some(f.note.clone()).filter(|n| !n.is_empty()))
}
fn codec(c: &Codec) -> Option<String> {
    match c {
        Codec::Is(c) => options::codec(c),
        _ => None,
    }
}
fn known(ending: &str) -> &'static str {
    ["mp4", "webm", "mkv", "mov", "flv", "m4a", "mp3", "opus", "ogg"]
        .into_iter()
        .find(|e| *e == ending)
        .unwrap_or("mp4")
}
fn sound_ending(s: &Format) -> &'static str {
    known(&s.ending)
}
fn joined(webm: bool, sound: &Format) -> &'static str {
    match (webm, sound.webm) {
        (true, true) => "webm",
        (false, false) => "mp4",
        _ => "mkv",
    }
}
fn ending(f: &Format, sound: Option<&Format>) -> &'static str {
    sound.map_or_else(|| known(&f.ending), |s| joined(f.webm, s))
}

/// Subtitles that people wrote. Automatic ones are often wrong.
fn subtitles(v: &Value) -> Vec<Choice> {
    let Some(all) = v.as_object() else { return vec![] };
    let usable = all.iter().filter(|(id, list)| {
        let has_vtt = list.as_array().is_some_and(|l| l.iter().any(|s| s["ext"] == "vtt"));
        plain(id) && *id != "live_chat" && *id != "all" && has_vtt
    });
    let choice = |(id, list): (&String, &Value)| Choice {
        id: id.clone(),
        height: None,
        fps: None,
        format: "vtt".into(),
        codec: None,
        size: None,
        exact: false,
        language: Some(id.clone()),
        name: list.as_array().and_then(|l| l.iter().find_map(|s| text(&s["name"]))),
    };
    usable.map(choice).take(40).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn f(id: &str, ext: &str, height: u64, v: &str, a: &str, size: u64) -> Value {
        let h = if height > 0 { json!(height) } else { Value::Null };
        json!({"format_id": id, "ext": ext, "height": h, "fps": 30, "vcodec": v, "acodec": a, "filesize": size, "protocol": "https", "tbr": size})
    }
    fn youtube() -> Value {
        let mut dub = f("140-1", "m4a", 0, "none", "mp4a.40.2", 11);
        dub["language"] = json!("fr");
        let mut dub_webm = f("251-1", "webm", 0, "none", "opus", 9);
        dub_webm["language"] = json!("fr");
        let mut own = vec![f("140", "m4a", 0, "none", "mp4a.40.2", 10), f("251", "webm", 0, "none", "opus", 8)];
        for o in &mut own {
            o["language"] = json!("en");
            o["language_preference"] = json!(10);
        }
        let mut drc = own[0].clone();
        (drc["format_id"], drc["format_note"], drc["filesize"]) = (json!("140-drc"), json!("medium, DRC"), json!(99));
        let mut formats = vec![
            json!({"format_id": "sb0", "ext": "mhtml", "protocol": "mhtml", "vcodec": "none", "acodec": "none"}),
            f("18", "mp4", 360, "avc1.42001E", "mp4a.40.2", 30),
            f("134", "mp4", 360, "avc1.4d401e", "none", 200),
            f("396", "mp4", 360, "av01.0.01M.08", "none", 150),
            f("243", "webm", 360, "vp9", "none", 160),
            f("401", "mp4", 2160, "av01.0.13M.08", "none", 7000),
            f("315", "webm", 2160, "vp9", "none", 9000),
            f("bad;id", "mp4", 4320, "avc1", "none", 1),
            dub,
            dub_webm,
            drc,
        ];
        formats.append(&mut own);
        json!({"_type": "video", "title": "A film", "duration": 635, "live_status": "not_live", "availability": "public",
            "formats": formats, "subtitles": {"en": [{"ext": "vtt", "name": "English"}], "live_chat": [{"ext": "json"}]}})
    }
    fn read(v: &Value, ffmpeg: bool) -> Result<Video> {
        Video::read(v.to_string().into_bytes(), ffmpeg)
    }

    #[test]
    fn lists_one_useful_choice_for_each_height() {
        let v = read(&youtube(), true).unwrap();
        let rows: Vec<_> =
            v.found.videos.iter().map(|c| (&*c.id, c.height, &*c.format, c.codec.as_deref(), c.size)).collect();
        assert_eq!(
            rows,
            [
                ("401", Some(2160), "mp4", Some("AV1"), Some(7010)),
                ("315", Some(2160), "webm", Some("VP9"), Some(9008)),
                ("134", Some(360), "mp4", Some("H.264"), Some(210)),
            ]
        );
        let sounds: Vec<_> = v.found.sounds.iter().map(|c| (&*c.id, c.language.as_deref())).collect();
        assert_eq!(sounds, [("140", Some("en")), ("140-1", Some("fr"))], "the original language is first");
        assert_eq!(v.found.subtitles.len(), 1);
        assert_eq!((v.title.as_deref(), v.found.seconds), (Some("A film"), Some(635)));
    }

    #[test]
    fn plans_only_what_was_listed() {
        let v = read(&youtube(), true).unwrap();
        let plan = |p: Pick| {
            let p = v.plan(&p).unwrap();
            (p.format, p.ending, p.size)
        };
        let of = |video: &str, sound: Option<&str>| Pick {
            video: Some(video.into()),
            sound: sound.map(Into::into),
            ..Default::default()
        };
        assert_eq!(plan(Pick::default()), ("401+140".into(), "mp4", Some(7010)));
        assert_eq!(plan(Pick::up_to(Some(720))), ("134+140".into(), "mp4", Some(210)));
        assert_eq!(plan(Pick::up_to(Some(100))), ("134+140".into(), "mp4", Some(210)), "the smallest one");
        assert_eq!(plan(of("315", None)), ("315+251".into(), "webm", Some(9008)));
        assert_eq!(
            plan(of("315", Some("140-1"))),
            ("315+251-1".into(), "webm", Some(9009)),
            "same language, fitting file"
        );
        assert_eq!(plan(of("bestvideo[height>1]", None)), ("401+140".into(), "mp4", Some(7010)), "not an id");
        let alone = Pick { sound: Some("140".into()), subtitle: Some("../x".into()), ..Default::default() };
        assert_eq!(v.plan(&alone).unwrap().subtitle, None);
        assert_eq!(plan(alone), ("140".into(), "m4a", Some(10)));
    }

    #[test]
    fn without_ffmpeg_only_complete_files_are_left() {
        let v = read(&youtube(), false).unwrap();
        assert_eq!(v.found.videos.iter().map(|c| &*c.id).collect::<Vec<_>>(), ["18"]);
        assert!(v.found.ffmpeg_missing);
        assert_eq!(v.plan(&Pick::default()).unwrap().format, "18");
    }

    #[test]
    fn names_qualities_without_a_height() {
        let one = |id| json!({"format_id": id, "ext": "mp4", "protocol": "https"});
        let v = read(&json!({"_type": "video", "title": "t", "formats": [one("sd"), one("hd")]}), true).unwrap();
        assert_eq!(v.found.videos.iter().map(|c| c.name.as_deref().unwrap()).collect::<Vec<_>>(), ["HD", "SD"]);
        let p = v.plan(&Pick::default()).unwrap();
        assert_eq!((&*p.format, p.ending, p.joined, p.size), ("hd", "mp4", false, None));
    }

    #[test]
    fn refuses_protected_live_and_paid_videos() {
        let code = |change: &dyn Fn(&mut Value)| {
            let mut v = youtube();
            change(&mut v);
            read(&v, true).err().map(|e| e.code())
        };
        let drm = |v: &mut Value, with: Value| {
            v["formats"].as_array_mut().unwrap().iter_mut().for_each(|f| f["has_drm"] = with.clone())
        };
        assert_eq!(code(&|v| drm(v, json!(true))), Some("drm_protected"));
        assert_eq!(code(&|v| drm(v, json!("maybe"))), Some("drm_protected"));
        assert_eq!(code(&|v| v["live_status"] = json!("is_live")), Some("live_stream"));
        assert_eq!(code(&|v| v["availability"] = json!("subscriber_only")), Some("login_or_paywall"));
        assert_eq!(code(&|v| v["_type"] = json!("playlist")), Some("site_failed"));
        assert_eq!(code(&|v| v["formats"] = json!([])), Some("video_unavailable"));
        assert_eq!(code(&|_| ()), None);
    }
}
