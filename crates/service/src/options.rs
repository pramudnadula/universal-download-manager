//! Lists what a link really offers, before anything is downloaded.

use crate::{Result, Service, ServiceError, media};
use futures_util::{StreamExt, stream};
use serde::Serialize;
use std::time::Duration;
use udm_core::{
    DownloadId, DownloadKind,
    policy::{self, ApprovedJob, Candidate, Verdict},
};
use udm_engine::{EngineError, Meta};
use udm_media::{Container, Entry, Menu, Pick, Refusal, Track, dash, hls};

const WAIT: Duration = Duration::from_secs(20);
/// Enough for any real stream, and small enough for one message.
const MOST: usize = 40;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub id: String,
    pub height: Option<u64>,
    pub fps: Option<u64>,
    /// The ending of the file that will be saved.
    pub format: String,
    pub codec: Option<String>,
    pub size: Option<u64>,
    /// False when the size is only an estimate.
    pub exact: bool,
    pub language: Option<String>,
    pub name: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub kind: DownloadKind,
    pub videos: Vec<Choice>,
    /// Tracks that can be saved alone, or picked for a video.
    pub sounds: Vec<Choice>,
    pub subtitles: Vec<Choice>,
    pub seconds: Option<u64>,
    /// Some options were left out, because FFmpeg must join them.
    pub ffmpeg_missing: bool,
}
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Options {
    Found(Found),
    NotAllowed { verdict: Verdict },
}

/// A playlist inside a stream, after it was read.
enum Inner {
    Track(Track),
    /// The site did not give it, so the option is left out.
    Gone,
}

impl Service {
    /// Reads every list of a stream, but no media. Nothing is added or saved.
    pub async fn options(&self, mut c: Candidate, private_confirmed: bool) -> Result<Options> {
        self.settle(&mut c);
        let approve = |c: &Candidate| policy::approve(DownloadId::new(), c, &self.context_for(c, private_confirmed));
        let mut job = match approve(&c) {
            Ok(job) => job,
            Err(verdict) => return Ok(Options::NotAllowed { verdict }),
        };
        if c.kind == DownloadKind::Site {
            return match self.look_at(&job, false).await {
                Ok(v) => Ok(Options::Found(v.found.clone())),
                Err(ServiceError::Refused(r)) => Ok(Options::NotAllowed { verdict: verdict(r) }),
                Err(e) => Err(e),
            };
        }
        let work = async {
            if c.kind == DownloadKind::File {
                let meta = self.0.engine.check(&job).await?;
                match stream_type(&meta) {
                    None => return Ok(Options::Found(file(&job, &meta))),
                    // A link without an ending can still be a stream.
                    Some(kind) => c.kind = kind,
                }
                job = match approve(&c) {
                    Ok(job) => job,
                    Err(verdict) => return Ok(Options::NotAllowed { verdict }),
                };
            }
            self.stream_options(&job).await.map(Options::Found)
        };
        match tokio::time::timeout(WAIT, work).await {
            Err(_) => Err(EngineError::Incomplete.into()),
            Ok(Err(ServiceError::Refused(r))) => Ok(Options::NotAllowed { verdict: verdict(r) }),
            Ok(r) => r,
        }
    }

    async fn stream_options(&self, job: &ApprovedJob) -> Result<Found> {
        let ffmpeg = media::find_ffmpeg().is_some();
        let (base, text) = self.0.engine.peek(job, job.url(), media::MAX_PLAYLIST).await?;
        let mut menu = if job.kind() == DownloadKind::Dash {
            dash::menu(&text, &base)?
        } else if let Some(menu) = hls::menu(&text, &base)? {
            menu
        } else {
            let hls::Hls::Media(t) = hls::read(&text, &base, &Pick::default())? else {
                unreachable!("not a main list")
            };
            let video = choice(&Entry::default(), Some(&t), None, t.millis, None);
            return Ok(Found {
                kind: job.kind(),
                videos: vec![video],
                sounds: vec![],
                subtitles: vec![],
                seconds: t.millis.map(|m| m / 1000),
                ffmpeg_missing: false,
            });
        };
        for list in [&mut menu.videos, &mut menu.sounds, &mut menu.subtitles] {
            list.truncate(MOST);
        }
        let (videos, sounds) = if job.kind() == DownloadKind::Dash {
            (vec![None; menu.videos.len()], vec![None; menu.sounds.len()])
        } else {
            let videos = self.inner(job, &mut menu.videos).await?;
            let sounds = self.inner(job, &mut menu.sounds).await?;
            self.inner(job, &mut menu.subtitles).await?;
            (videos.into_iter().map(Some).collect(), sounds.into_iter().map(Some).collect())
        };
        let found = list(job.kind(), &menu, &videos, &sounds, ffmpeg);
        if found.videos.is_empty() && found.sounds.is_empty() {
            return Err(if found.ffmpeg_missing { ServiceError::FfmpegMissing } else { EngineError::NotFound.into() });
        }
        Ok(found)
    }

    /// Reads the playlist of each entry and removes entries that are gone. A
    /// protected one refuses the whole stream.
    async fn inner(&self, job: &ApprovedJob, entries: &mut Vec<Entry>) -> Result<Vec<Track>> {
        let read = |url: Option<url::Url>| async move {
            let Some(url) = url else { return Ok(Inner::Gone) };
            let Ok((base, text)) = self.0.engine.peek(job, &url, media::MAX_PLAYLIST).await else {
                return Ok(Inner::Gone);
            };
            match hls::read(&text, &base, &Pick::default()) {
                Ok(hls::Hls::Media(t)) => Ok(Inner::Track(t)),
                Ok(hls::Hls::Choice { .. }) => Ok(Inner::Gone),
                Err(r) if r.reason == policy::Reason::UnsupportedFormat => Ok(Inner::Gone),
                Err(r) => Err(ServiceError::Refused(r)),
            }
        };
        let urls: Vec<_> = entries.iter().map(|e| e.url.clone()).collect();
        let all: Vec<_> = stream::iter(urls).map(read).buffered(4).collect().await;
        let mut tracks = vec![];
        let mut kept = vec![];
        for (e, t) in std::mem::take(entries).into_iter().zip(all) {
            if let Inner::Track(t) = t? {
                kept.push(Entry { container: Some(t.container), ..e });
                tracks.push(t);
            }
        }
        *entries = kept;
        Ok(tracks)
    }
}

pub(crate) fn verdict(r: Refusal) -> Verdict {
    r.protection.map_or_else(|| Verdict::refused(r.reason), Verdict::drm)
}

fn list(kind: DownloadKind, menu: &Menu, videos: &[Option<Track>], sounds: &[Option<Track>], ffmpeg: bool) -> Found {
    let mut ffmpeg_missing = false;
    let mut allowed = |needed: bool| {
        ffmpeg_missing |= needed && !ffmpeg;
        !needed || ffmpeg
    };
    let millis = videos.iter().chain(sounds).flatten().find_map(|t| t.millis).or(menu.millis);
    let sound_of = |v: &Entry| menu.sounds.iter().position(|s| Some(&s.id) == v.sound.as_ref());
    let mut out: Vec<Choice> = vec![];
    for (v, t) in menu.videos.iter().zip(videos) {
        if !allowed(v.sound.is_some()) {
            continue;
        }
        let sound = sound_of(v);
        let own = sound.and_then(|i| Some((menu.sounds[i].container?, sounds[i].as_ref())));
        out.push(choice(v, t.as_ref(), own, millis, v.container));
    }
    out.sort_by_key(|v| std::cmp::Reverse((v.height, v.size)));
    let mut heard: Vec<Choice> = vec![];
    for (s, t) in menu.sounds.iter().zip(sounds) {
        if allowed(s.container == Some(Container::Ts)) {
            let c = choice(s, t.as_ref(), None, millis, s.container);
            heard.push(Choice { height: None, format: sound_format(s.container, &c.format), ..c });
        }
    }
    let subtitles = menu.subtitles.iter().map(|s| Choice {
        id: s.id.clone(),
        height: None,
        fps: None,
        format: "vtt".into(),
        codec: None,
        size: None,
        exact: false,
        language: short(&s.language),
        name: short(&s.name),
    });
    let subtitles = subtitles.collect();
    Found { kind, videos: out, sounds: heard, subtitles, seconds: millis.map(|m| m / 1000), ffmpeg_missing }
}

fn sound_format(c: Option<Container>, other: &str) -> String {
    if matches!(c, Some(Container::Mp4 | Container::Ts)) { "m4a".into() } else { other.into() }
}

/// `sound` is the separate track that will be joined to this one.
fn choice(
    e: &Entry,
    track: Option<&Track>,
    sound: Option<(Container, Option<&Track>)>,
    millis: Option<u64>,
    container: Option<Container>,
) -> Choice {
    let container = track.map(|t| t.container).or(container).unwrap_or(Container::Mp4);
    let exact = track.and_then(Track::bytes).and_then(|n| match sound {
        None => Some(n),
        Some((_, s)) => Some(n + s?.bytes()?),
    });
    let guess = millis.filter(|_| e.bandwidth > 0).map(|m| e.bandwidth / 8 * m / 1000);
    let format = match sound {
        Some((s, _)) => media::joined_format(container, s),
        None => track.map_or_else(|| media::container_format(container), media::extension),
    };
    Choice {
        id: e.id.clone(),
        height: Some(e.height).filter(|h| *h > 0),
        fps: e.fps.map(|f| f.round() as u64).filter(|f| *f > 0),
        format: format.into(),
        codec: codec(&e.codecs),
        size: exact.or(guess).filter(|n| *n > 0),
        exact: exact.is_some(),
        language: short(&e.language),
        name: short(&e.name),
    }
}

/// Websites choose these texts, and one message to the browser is limited.
fn short(text: &Option<String>) -> Option<String> {
    text.as_ref().map(|t| t.chars().take(100).collect())
}

/// The first codec that people know by name.
pub(crate) fn codec(list: &str) -> Option<String> {
    const NAMES: [(&str, &str); 14] = [
        ("avc", "H.264"),
        ("hvc1", "H.265"),
        ("hev1", "H.265"),
        ("dvh", "Dolby Vision"),
        ("av01", "AV1"),
        ("vp09", "VP9"),
        ("vp9", "VP9"),
        ("vp8", "VP8"),
        ("mp4a", "AAC"),
        ("opus", "Opus"),
        ("ec-3", "Dolby Digital Plus"),
        ("ac-3", "Dolby Digital"),
        ("vorbis", "Vorbis"),
        ("flac", "FLAC"),
    ];
    let list = list.to_ascii_lowercase();
    let all: Vec<_> = list.split(',').map(str::trim).collect();
    NAMES.iter().find(|(k, _)| all.iter().any(|c| c.starts_with(k))).map(|(_, n)| (*n).into())
}

fn stream_type(m: &Meta) -> Option<DownloadKind> {
    match m.content_type.as_deref()? {
        "application/vnd.apple.mpegurl" | "application/x-mpegurl" | "audio/mpegurl" | "audio/x-mpegurl" => {
            Some(DownloadKind::Hls)
        }
        "application/dash+xml" => Some(DownloadKind::Dash),
        _ => None,
    }
}

fn file(job: &ApprovedJob, m: &Meta) -> Found {
    let format = media_ending(m).unwrap_or_else(|| {
        let (_, ext) = m.file_name.rsplit_once('.').unwrap_or_default();
        ext.to_ascii_lowercase().chars().take(10).collect()
    });
    let one = Choice {
        id: "file".into(),
        height: None,
        fps: None,
        format,
        codec: None,
        size: m.total,
        exact: m.total.is_some(),
        language: None,
        name: None,
    };
    let none = Vec::new;
    Found {
        kind: job.kind(),
        videos: vec![one],
        sounds: none(),
        subtitles: none(),
        seconds: None,
        ffmpeg_missing: false,
    }
}

/// The ending for a video or sound file. `None` for every other file.
pub(crate) fn media_ending(m: &Meta) -> Option<String> {
    let from_name = m.file_name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    if from_name.is_some() && matches!(crate::categories::media_kind(&m.file_name), "video" | "audio") {
        return from_name;
    }
    let ending = match m.content_type.as_deref()? {
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/quicktime" => "mov",
        "video/x-matroska" => "mkv",
        "video/mp2t" => "ts",
        "audio/mpeg" => "mp3",
        "audio/mp4" | "audio/x-m4a" => "m4a",
        "audio/aac" => "aac",
        "audio/ogg" => "ogg",
        "audio/flac" | "audio/x-flac" => "flac",
        "audio/wav" | "audio/x-wav" => "wav",
        "audio/webm" => "webm",
        _ => return None,
    };
    Some(ending.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_codecs() {
        for (list, want) in [
            ("mp4a.40.2, avc1.64001f", Some("H.264")),
            ("hev1.1", Some("H.265")),
            ("opus", Some("Opus")),
            ("new", None),
        ] {
            assert_eq!(codec(list).as_deref(), want);
        }
    }
}
