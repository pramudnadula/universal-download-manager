//! Reads HLS and DASH descriptions of finished, unencrypted media.
//!
//! This crate contains no decryption code. If protection is found, or if a
//! description cannot be fully understood, the answer is a refusal.

pub mod boxes;
pub mod dash;
pub mod hls;
pub mod vtt;

use serde::{Deserialize, Serialize};
use udm_core::policy::{Protection, Reason};
use url::Url;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub url: Url,
    /// First byte and length, when the segment is a piece of a larger file.
    pub range: Option<(u64, u64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Container {
    /// MPEG transport stream.
    Ts,
    /// Fragmented MP4.
    Mp4,
    WebM,
    /// Raw audio, such as AAC.
    Audio,
}

/// One video or audio track. Its segments joined in order form a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub init: Option<Segment>,
    pub segments: Vec<Segment>,
    pub container: Container,
    /// How long it plays, if the description says so.
    pub millis: Option<u64>,
}
impl Track {
    /// The exact size, when every segment names its bytes.
    pub fn bytes(&self) -> Option<u64> {
        self.init.iter().chain(&self.segments).map(|s| s.range.map(|r| r.1)).sum()
    }
}

/// One thing a stream offers: a video quality, a sound track or subtitles.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Entry {
    /// Names this entry when the same description is read again.
    pub id: String,
    pub width: u64,
    /// Zero when unknown.
    pub height: u64,
    pub fps: Option<f64>,
    /// Bits per second, of everything that plays together. Zero when unknown.
    pub bandwidth: u64,
    pub codecs: String,
    pub language: Option<String>,
    pub name: Option<String>,
    /// For HLS, the playlist to read. DASH describes everything in one document.
    pub url: Option<Url>,
    pub container: Option<Container>,
    /// The sound track that belongs to this video, if it is separate.
    pub sound: Option<String>,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Menu {
    pub videos: Vec<Entry>,
    pub sounds: Vec<Entry>,
    pub subtitles: Vec<Entry>,
    pub millis: Option<u64>,
}

/// What the user picked. `video` without a match falls back to `max_height`.
/// A sound track without a video means: only the sound.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Pick {
    pub max_height: Option<u64>,
    pub video: Option<String>,
    pub sound: Option<String>,
    pub subtitle: Option<String>,
}
impl Pick {
    pub fn sound_only(&self) -> bool {
        self.video.is_none() && self.sound.is_some()
    }
    pub fn up_to(max_height: Option<u64>) -> Self {
        Self { max_height, ..Self::default() }
    }
}

/// The best entry within the limit, or else the smallest one.
pub(crate) fn best<'a>(all: &'a [Entry], pick: &Pick) -> Option<&'a Entry> {
    let exact = all.iter().find(|e| Some(&e.id) == pick.video.as_ref());
    let fits = |e: &&Entry| pick.max_height.is_none_or(|max| e.height <= max);
    let rank = |e: &&Entry| (e.height, e.bandwidth);
    exact.or_else(|| all.iter().filter(fits).max_by_key(rank)).or_else(|| all.iter().min_by_key(rank))
}

pub(crate) fn only_sound(codecs: &str) -> bool {
    let known = ["mp4a", "ac-3", "ec-3", "opus", "flac", "mp3", "vorbis"];
    !codecs.trim().is_empty()
        && codecs.split(',').all(|c| known.iter().any(|k| c.trim().to_ascii_lowercase().starts_with(k)))
}

/// `audio` is set when sound is delivered separately and must be merged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub main: Track,
    pub audio: Option<Track>,
    /// WebVTT text, in one or more pieces.
    pub subtitle: Option<Track>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{}", .reason.message())]
pub struct Refusal {
    pub reason: Reason,
    pub protection: Option<Protection>,
}
impl Refusal {
    pub(crate) fn new(reason: Reason) -> Self {
        Self { reason, protection: None }
    }
    pub(crate) fn drm(protection: Protection) -> Self {
        Self { reason: Reason::DrmProtected, protection: Some(protection) }
    }
}
pub(crate) fn unrecognised() -> Refusal {
    Refusal::new(Reason::UnrecognisedManifest)
}

/// Different video heights, best first.
pub(crate) fn sorted(all: impl Iterator<Item = u64>) -> Vec<u64> {
    let mut all: Vec<u64> = all.filter(|h| *h > 0).collect();
    all.sort_unstable_by(|a, b| b.cmp(a));
    all.dedup();
    all
}

const MAX_SEGMENTS: usize = 100_000;

pub(crate) fn join(base: &Url, rel: &str) -> Result<Url, Refusal> {
    let u = base.join(rel.trim()).map_err(|_| unrecognised())?;
    if matches!(u.scheme(), "http" | "https") { Ok(u) } else { Err(unrecognised()) }
}

/// Recognises DRM systems by the names and ids used in HLS and DASH.
pub(crate) fn protection_of(text: &str) -> Protection {
    let t = text.to_ascii_lowercase();
    if t.contains("edef8ba9-79d6-4ace-a3c8-27dcd51d21ed") || t.contains("widevine") {
        Protection::Widevine
    } else if t.contains("9a04f079-9840-4286-ab92-e65be0885f95") || t.contains("playready") {
        Protection::Playready
    } else if t.contains("com.apple.streamingkeydelivery")
        || t.contains("94ce86fb-07ff-4f43-adb8-93d2fa968ca2")
        || t.contains("skd://")
    {
        Protection::Fairplay
    } else {
        Protection::Unknown
    }
}
