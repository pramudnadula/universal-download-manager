//! Tells a browser where the host program is. This runs only when the user asks.

use crate::HOST_NAME;
use serde_json::json;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Fixed by the public key in the extension's manifest.
pub const CHROME_EXTENSION_ID: &str = "aooemjkbjabcelpecpheoplpogimnjgb";
pub const FIREFOX_EXTENSION_ID: &str = "extension@udm.example";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Browser {
    Chrome,
    Chromium,
    Brave,
    Edge,
    Firefox,
}

impl Browser {
    pub const ALL: [Browser; 5] = [Self::Chrome, Self::Chromium, Self::Brave, Self::Edge, Self::Firefox];

    pub fn name(self) -> &'static str {
        match self {
            Self::Chrome => "Chrome",
            Self::Chromium => "Chromium",
            Self::Brave => "Brave",
            Self::Edge => "Edge",
            Self::Firefox => "Firefox",
        }
    }
    pub fn from_name(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.name().eq_ignore_ascii_case(s))
    }

    /// The browser's own settings folder for this user.
    fn profile_root(self, home: &Path) -> Option<PathBuf> {
        let rel = if cfg!(target_os = "macos") {
            match self {
                Self::Chrome => "Library/Application Support/Google/Chrome",
                Self::Chromium => "Library/Application Support/Chromium",
                Self::Brave => "Library/Application Support/BraveSoftware/Brave-Browser",
                Self::Edge => "Library/Application Support/Microsoft Edge",
                Self::Firefox => "Library/Application Support/Mozilla",
            }
        } else if cfg!(target_os = "linux") {
            match self {
                Self::Chrome => ".config/google-chrome",
                Self::Chromium => ".config/chromium",
                Self::Brave => ".config/BraveSoftware/Brave-Browser",
                Self::Edge => ".config/microsoft-edge",
                Self::Firefox => ".mozilla",
            }
        } else {
            return None; // Windows uses the registry, which is not written yet.
        };
        Some(home.join(rel))
    }

    fn manifest_path(self, home: &Path) -> Option<PathBuf> {
        if self.shares_chrome_folder() {
            return Self::Chrome.manifest_path(home);
        }
        let folder = if self == Self::Firefox && cfg!(target_os = "linux") {
            "native-messaging-hosts"
        } else {
            "NativeMessagingHosts"
        };
        Some(self.profile_root(home)?.join(folder).join(format!("{HOST_NAME}.json")))
    }

    /// Brave on a Mac looks for host programs only in Chrome's folder, so both
    /// are connected and disconnected together. Checked with Brave 157.
    pub fn shares_chrome_folder(self) -> bool {
        cfg!(target_os = "macos") && self == Self::Brave
    }

    pub fn is_installed(self, home: &Path) -> bool {
        self.profile_root(home).is_some_and(|p| p.is_dir())
    }
    pub fn is_connected(self, home: &Path, host: &Path) -> bool {
        self.manifest_path(home)
            .and_then(|p| fs::read(p).ok())
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .is_some_and(|v| v["path"].as_str().is_some_and(|p| Path::new(p) == host))
    }
}

pub fn manifest(browser: Browser, host: &Path) -> serde_json::Value {
    let mut m = json!({
        "name": HOST_NAME,
        "description": "Universal Download Manager browser connection",
        "path": host,
        "type": "stdio",
    });
    if browser == Browser::Firefox {
        m["allowed_extensions"] = json!([FIREFOX_EXTENSION_ID]);
    } else {
        m["allowed_origins"] = json!([format!("chrome-extension://{CHROME_EXTENSION_ID}/")]);
    }
    m
}

pub fn connect(browser: Browser, home: &Path, host: &Path) -> io::Result<PathBuf> {
    if !host.is_file() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "the browser connection program is missing"));
    }
    let path = browser.manifest_path(home).ok_or(io::ErrorKind::Unsupported)?;
    fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let temp = path.with_extension("json.new");
    fs::write(&temp, serde_json::to_vec_pretty(&manifest(browser, host))?)?;
    fs::rename(&temp, &path)?;
    Ok(path)
}

pub fn disconnect(browser: Browser, home: &Path) -> io::Result<()> {
    let path = browser.manifest_path(home).ok_or(io::ErrorKind::Unsupported)?;
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}
