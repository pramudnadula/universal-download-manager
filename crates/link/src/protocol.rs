use serde::{Deserialize, Serialize};
use udm_core::{
    DownloadId, DownloadState,
    policy::{Candidate, Verdict},
};
use udm_service::{Found, Pick, SiteInfo, Websites};

/// Version 1 came with 0.1. Its requests still work and get version 1 answers.
pub const VERSIONS: std::ops::RangeInclusive<u32> = 1..=2;

/// First message from the host. The browser told the host who the extension is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Client {
    pub browser: String,
    pub extension_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub v: u32,
    pub request_id: String,
    #[serde(flatten)]
    pub body: RequestBody,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum RequestBody {
    Hello {},
    Propose {
        candidate: Candidate,
        /// Set when the browser is already downloading this file.
        #[serde(default)]
        take_over: Option<TakeOver>,
        /// The quality the user picked, for streams.
        #[serde(default)]
        max_height: Option<u64>,
        /// The user's choice from `Options`. Since version 2.
        #[serde(default)]
        pick: Option<Pick>,
        /// The user wants the same media a second time. Since version 2.
        #[serde(default)]
        again: bool,
    },
    /// Asks for everything a link offers, without downloading it. Since version 2.
    Options {
        candidate: Candidate,
    },
    /// The page loaded the same media through a newer link. Since version 2.
    Renew {
        id: DownloadId,
        url: String,
    },
    /// Asks which qualities a stream offers, without downloading it.
    Inspect {
        candidate: Candidate,
    },
    /// Asks about a page of a website that the app knows. Sent after a click.
    Describe {
        page_url: String,
    },
    /// Asks whether website downloads are on. It names no page, so the
    /// extension may ask before a click.
    Websites {},
    Status {
        id: DownloadId,
    },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TakeOver {
    #[serde(default)]
    pub total_bytes: Option<u64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    pub v: u32,
    pub request_id: String,
    #[serde(flatten)]
    pub body: ReplyBody,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum ReplyBody {
    Ready {
        approved: bool,
        app_version: String,
    },
    /// Only now may the extension cancel the browser's own download.
    Accepted {
        id: DownloadId,
    },
    Verdict {
        verdict: Verdict,
    },
    Qualities {
        heights: Vec<u64>,
    },
    Options {
        options: Found,
    },
    /// The same media is already on the app's list.
    Duplicate {
        id: DownloadId,
        name: String,
        finished: bool,
    },
    Renewed {
        used: bool,
    },
    /// Empty when the app does not know the website.
    Site {
        site: Option<Box<SiteInfo>>,
    },
    Websites {
        state: Websites,
    },
    Status {
        id: DownloadId,
        state: DownloadState,
        received: u64,
        total: Option<u64>,
        error_code: Option<String>,
        /// Since version 2.
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    Error {
        code: ErrorCode,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    AppNotRunning,
    NotApproved,
    BadRequest,
    VersionMismatch,
    Busy,
    /// The app could not get the same file, so the browser should keep it.
    CannotTakeOver,
    /// The stream's list could not be read from the site.
    Unreachable,
    /// The stream needs FFmpeg, which is not installed.
    FfmpegMissing,
    /// The website removed the video, or never had it.
    VideoUnavailable,
    /// The website wants fewer requests.
    SiteBusy,
    /// yt-dlp could not read the page. An update may help.
    SiteFailed,
}

impl Reply {
    pub fn error(v: u32, request_id: impl Into<String>, code: ErrorCode) -> Self {
        Self { v, request_id: request_id.into(), body: ReplyBody::Error { code } }
    }
    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }
}
