use std::{error::Error as StdError, time::Duration};

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("stopped")]
    Stopped,
    #[error("the address is on a private network")]
    PrivateAddress,
    #[error("the site redirected from a secure to an insecure address")]
    InsecureRedirect,
    #[error("the site redirected too many times or to an unsupported address")]
    BadRedirect,
    #[error("the site requires sign-in or payment")]
    LoginRequired,
    #[error("the site refused access")]
    Forbidden,
    #[error("the file was not found or the link has expired")]
    NotFound,
    #[error("the site is busy")]
    Busy { retry_after: Option<Duration> },
    #[error("the site answered with status {0}")]
    Status(u16),
    #[error("the site sent a web page instead of the file")]
    UnexpectedPage,
    #[error("the file changed on the server")]
    SourceChanged,
    #[error("the site sent a different part of the file than requested")]
    BadRange,
    #[error("the connection ended early")]
    Incomplete,
    #[error("the connection failed")]
    Network(#[source] reqwest::Error),
    #[error("the disk is full")]
    DiskFull,
    #[error("the file could not be written")]
    Io(#[source] std::io::Error),
    #[error("the file does not match its expected checksum")]
    ChecksumMismatch,
    #[error("the download state could not be saved: {0}")]
    State(String),
}

impl EngineError {
    /// Stable code stored in the database and translated by the interface.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Stopped => "stopped",
            Self::PrivateAddress => "private_address",
            Self::InsecureRedirect => "insecure_redirect",
            Self::BadRedirect => "bad_redirect",
            Self::LoginRequired => "login_or_paywall",
            Self::Forbidden => "forbidden",
            Self::NotFound => "expired_link",
            Self::Busy { .. } => "site_busy",
            Self::Status(_) => "http_error",
            Self::UnexpectedPage => "unexpected_page",
            Self::SourceChanged => "source_changed",
            Self::BadRange => "bad_range",
            Self::Incomplete => "incomplete",
            Self::Network(_) => "network",
            Self::DiskFull => "disk_full",
            Self::Io(_) => "disk_error",
            Self::ChecksumMismatch => "checksum_mismatch",
            Self::State(_) => "state_error",
        }
    }

    pub fn is_retryable(&self) -> bool {
        match self {
            Self::Busy { .. } | Self::Incomplete | Self::Network(_) => true,
            Self::Status(s) => *s == 408 || *s >= 500,
            _ => false,
        }
    }
}

impl From<std::io::Error> for EngineError {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => Self::DiskFull,
            _ => Self::Io(e),
        }
    }
}

/// Raised inside the HTTP client by our address and redirect checks.
#[derive(Debug, Clone, Copy, thiserror::Error)]
pub(crate) enum Blocked {
    #[error("private address")]
    Private,
    #[error("insecure redirect")]
    Insecure,
    #[error("bad redirect")]
    Redirect,
}

impl From<reqwest::Error> for EngineError {
    fn from(e: reqwest::Error) -> Self {
        let mut cause: Option<&(dyn StdError + 'static)> = Some(&e);
        while let Some(c) = cause {
            match c.downcast_ref::<Blocked>() {
                Some(Blocked::Private) => return Self::PrivateAddress,
                Some(Blocked::Insecure) => return Self::InsecureRedirect,
                Some(Blocked::Redirect) => return Self::BadRedirect,
                None => cause = c.source(),
            }
        }
        // Links can hold private tokens, so they are removed before logging.
        Self::Network(e.without_url())
    }
}
