//! Types and rules shared by every layer. This crate does no network or disk
//! writing, so its rules can be tested on their own.

pub mod names;
pub mod policy;

use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

/// Created by this app. Engine-specific ids never leave their adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DownloadId(uuid::Uuid);

impl DownloadId {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(uuid::Uuid::now_v7())
    }
}
impl fmt::Display for DownloadId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
impl FromStr for DownloadId {
    type Err = uuid::Error;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        s.parse().map(Self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadKind {
    File,
    Hls,
    Dash,
    /// A page of a website, saved through a separate program.
    Site,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadState {
    Checking,
    Queued,
    Running,
    Paused,
    Processing,
    Completed,
    Failed,
    Cancelled,
}

macro_rules! text_enum {
    ($t:ty { $($v:ident => $s:literal),+ $(,)? }) => {
        impl $t {
            pub fn as_str(self) -> &'static str { match self { $(Self::$v => $s),+ } }
        }
        impl FromStr for $t {
            type Err = String;
            fn from_str(s: &str) -> Result<Self, String> {
                match s { $($s => Ok(Self::$v),)+ _ => Err(format!("unknown value: {s}")) }
            }
        }
    };
}
text_enum!(DownloadKind { File => "file", Hls => "hls", Dash => "dash", Site => "site" });
text_enum!(DownloadState {
    Checking => "checking", Queued => "queued", Running => "running", Paused => "paused",
    Processing => "processing", Completed => "completed", Failed => "failed", Cancelled => "cancelled",
});

/// One byte range of a file. `durable` bytes are safely on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub index: u32,
    pub start: u64,
    /// Last byte, inclusive. `None` when the server did not give a size.
    pub end: Option<u64>,
    pub durable: u64,
}

impl Part {
    pub fn is_complete(&self) -> bool {
        self.end.is_some_and(|e| self.start + self.durable > e)
    }
}

/// Proves that a server still has the same file, so a resume never mixes versions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Validator {
    Etag(String),
    LastModified(String),
}

impl Validator {
    pub fn value(&self) -> &str {
        match self {
            Validator::Etag(v) | Validator::LastModified(v) => v,
        }
    }
}
