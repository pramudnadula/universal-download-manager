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

/// Where browsers look. Tests use their own place, so they never change the
/// browsers of the person who runs them.
pub struct Place {
    pub home: PathBuf,
    /// The registry folder under HKEY_CURRENT_USER. Only Windows uses it.
    pub registry: String,
}
impl Place {
    pub fn user(home: PathBuf) -> Self {
        Self { home, registry: "Software".into() }
    }
}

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
    fn profile_root(self, place: &Place) -> Option<PathBuf> {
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
        } else if cfg!(windows) {
            match self {
                Self::Chrome => "AppData/Local/Google/Chrome",
                Self::Chromium => "AppData/Local/Chromium",
                Self::Brave => "AppData/Local/BraveSoftware/Brave-Browser",
                Self::Edge => "AppData/Local/Microsoft/Edge",
                Self::Firefox => "AppData/Roaming/Mozilla/Firefox",
            }
        } else {
            return None;
        };
        Some(place.home.join(rel))
    }

    fn manifest_path(self, place: &Place) -> Option<PathBuf> {
        if self.shares_chrome_folder() {
            return Self::Chrome.manifest_path(place);
        }
        if cfg!(windows) {
            // The registry holds this path, so the file can be in our own folder.
            let folder = place.home.join("AppData/Local").join(crate::APP_ID).join("browsers");
            return Some(folder.join(format!("{}.json", self.name().to_lowercase())));
        }
        let folder = if self == Self::Firefox && cfg!(target_os = "linux") {
            "native-messaging-hosts"
        } else {
            "NativeMessagingHosts"
        };
        Some(self.profile_root(place)?.join(folder).join(format!("{HOST_NAME}.json")))
    }

    /// Brave looks for host programs in Chrome's place, so both are connected
    /// and disconnected together. Checked with Brave 157 on a Mac. On Windows
    /// this follows Chromium's source, where browsers without a place of their
    /// own also read Chrome's registry key.
    pub fn shares_chrome_folder(self) -> bool {
        cfg!(any(target_os = "macos", windows)) && self == Self::Brave
    }

    #[cfg(windows)]
    fn registry_key(self, place: &Place) -> String {
        let vendor = match self {
            Self::Chrome | Self::Brave => r"Google\Chrome",
            Self::Chromium => "Chromium",
            Self::Edge => r"Microsoft\Edge",
            Self::Firefox => "Mozilla",
        };
        format!(r"{}\{vendor}\NativeMessagingHosts\{HOST_NAME}", place.registry)
    }

    pub fn is_installed(self, place: &Place) -> bool {
        self.profile_root(place).is_some_and(|p| p.is_dir())
    }
    pub fn is_connected(self, place: &Place, host: &Path) -> bool {
        let file = self.manifest_path(place);
        #[cfg(windows)]
        let file = file.filter(|f| {
            winreg::HKCU
                .open_subkey(self.registry_key(place))
                .and_then(|k| k.get_value::<std::ffi::OsString, _>(""))
                .is_ok_and(|v| Path::new(&v) == f)
        });
        file.and_then(|p| fs::read(p).ok())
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

pub fn connect(browser: Browser, place: &Place, host: &Path) -> io::Result<PathBuf> {
    if !host.is_file() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "the browser connection program is missing"));
    }
    let path = browser.manifest_path(place).ok_or(io::ErrorKind::Unsupported)?;
    fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let temp = path.with_extension("json.new");
    fs::write(&temp, serde_json::to_vec_pretty(&manifest(browser, host))?)?;
    fs::rename(&temp, &path)?;
    #[cfg(windows)]
    winreg::HKCU.create_subkey(browser.registry_key(place))?.0.set_value("", &path.as_os_str())?;
    Ok(path)
}

pub fn disconnect(browser: Browser, place: &Place) -> io::Result<()> {
    let path = browser.manifest_path(place).ok_or(io::ErrorKind::Unsupported)?;
    #[cfg(windows)]
    match winreg::HKCU.delete_subkey(browser.registry_key(place)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}
