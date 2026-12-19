//! Reads HLS and DASH descriptions of finished, unencrypted media.
//!
//! This crate contains no decryption code. If protection is found, or if a
//! description cannot be fully understood, the answer is a refusal.

pub mod boxes;
pub mod dash;
pub mod hls;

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
}

/// `audio` is set when sound is delivered separately and must be merged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub main: Track,
    pub audio: Option<Track>,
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
