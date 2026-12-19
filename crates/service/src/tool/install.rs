//! Fetches yt-dlp and Deno from their official releases on GitHub.

use super::{failed, run::Program};
use crate::{Result, Service, ServiceError};
use std::{
    io::{Cursor, Read},
    path::Path,
};
use tokio_util::sync::CancellationToken;
use udm_core::{
    DownloadId, DownloadKind,
    policy::{self, Candidate},
};
use udm_engine::EngineError;

const LATEST: &str = "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest";
const MOST: usize = 150 << 20;
/// Deno changes less often than websites, so the app names the exact file.
const DENO: &str = "2.9.9";

/// yt-dlp's file, Deno's file, and the checksum of Deno's file.
fn files() -> Option<(&'static str, &'static str, &'static str)> {
    Some(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => (
            "yt-dlp_macos",
            "deno-aarch64-apple-darwin.zip",
            "09a92f9c78ae8f6215631156dd5585f038aa81f9e20d185d6f8a7dcfe925e17f",
        ),
        ("macos", "x86_64") => (
            "yt-dlp_macos",
            "deno-x86_64-apple-darwin.zip",
            "a9b39ef1fb1839eb3a5c37573f3967ce43be4ea0cc0592cacec7a924b2f9e6cb",
        ),
        ("windows", "x86_64") => (
            "yt-dlp.exe",
            "deno-x86_64-pc-windows-msvc.zip",
            "efdeb5d780faba02b4af2dddaaae6b360c188f97f0e43774df56e0240b7aeade",
        ),
        ("windows", "aarch64") => (
            "yt-dlp_arm64.exe",
            "deno-aarch64-pc-windows-msvc.zip",
            "ff26a561821d20dde72a982a69d5db2dfc70cec75abdfdf620666f4f076d9d41",
        ),
        ("linux", "x86_64") => (
            "yt-dlp_linux",
            "deno-x86_64-unknown-linux-gnu.zip",
            "96d071a7efe3104f3aab665ea4cfd7be8268a9b0e1ecdb4648b0108da91dd909",
        ),
        ("linux", "aarch64") => (
            "yt-dlp_linux_aarch64",
            "deno-aarch64-unknown-linux-gnu.zip",
            "038787cef2029b4c8260abfea17bbfd7b7af2d62e023d4d629d0006848c36df1",
        ),
        _ => return None,
    })
}
pub fn available() -> bool {
    files().is_some()
}
pub fn version(folder: &Path) -> Option<String> {
    let v = std::fs::read_to_string(folder.join("version")).ok()?;
    is_version(v.trim()).then(|| v.trim().into())
}
fn is_version(v: &str) -> bool {
    !v.is_empty() && v.len() <= 30 && v.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

/// The newest version, and the checksum that GitHub gives for this file.
fn newest(answer: &[u8], file: &str) -> Option<(String, String)> {
    let v: serde_json::Value = serde_json::from_slice(answer).ok()?;
    let tag = v["tag_name"].as_str().filter(|t| is_version(t))?;
    let asset = v["assets"].as_array()?.iter().find(|a| a["name"] == file)?;
    let sum = asset["digest"].as_str()?.strip_prefix("sha256:")?;
    (sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit())).then(|| (tag.into(), sum.to_ascii_lowercase()))
}

pub async fn run(s: &Service, folder: &Path) -> Result<()> {
    let (file, deno_file, deno_sum) = files().ok_or_else(|| failed("site_failed", "this computer is not supported"))?;
    tokio::fs::create_dir_all(folder).await.map_err(EngineError::from)?;
    let program = Program::in_folder(folder);
    let answer = fetch(s, LATEST, 4 << 20).await?;
    let (tag, sum) =
        newest(&answer, file).ok_or_else(|| failed("site_failed", "GitHub did not name a version of yt-dlp"))?;
    if version(folder).as_ref() != Some(&tag) || !program.yt_dlp().is_file() {
        let link = format!("https://github.com/yt-dlp/yt-dlp/releases/download/{tag}/{file}");
        place(fetch(s, &link, MOST).await?, &sum, &program.yt_dlp(), false).await?;
        tokio::fs::write(folder.join("version"), &tag).await.map_err(EngineError::from)?;
    }
    let note = folder.join("deno-version");
    if std::fs::read_to_string(&note).ok().as_deref() != Some(DENO) || !program.deno().is_file() {
        let link = format!("https://github.com/denoland/deno/releases/download/v{DENO}/{deno_file}");
        place(fetch(s, &link, MOST).await?, deno_sum, &program.deno(), true).await?;
        tokio::fs::write(note, DENO).await.map_err(EngineError::from)?;
    }
    let started = program.version().await?;
    if started != tag { Err(failed("site_failed", "yt-dlp did not start correctly")) } else { Ok(()) }
}

async fn fetch(s: &Service, link: &str, most: usize) -> Result<Vec<u8>> {
    let c = Candidate {
        url: link.into(),
        kind: DownloadKind::File,
        page_origin: None,
        suggested_name: None,
        title: None,
        encrypted_media_seen: false,
    };
    let job =
        policy::approve(DownloadId::new(), &c, &s.context(false)).map_err(|v| ServiceError::Invalid(v.message))?;
    Ok(s.0.engine.fetch_small(&job, job.url(), most, &CancellationToken::new()).await?.1)
}

/// Checks a program and puts it in place in one step. `packed` means a ZIP file.
async fn place(data: Vec<u8>, sum: &str, to: &Path, packed: bool) -> Result<()> {
    let (sum, to) = (sum.to_string(), to.to_path_buf());
    let work = move || -> Result<()> {
        let new = to.with_extension("new");
        std::fs::write(&new, &data).map_err(EngineError::from)?;
        let real = udm_engine::sha256_file(&new).map_err(EngineError::from)?;
        if real.iter().map(|b| format!("{b:02x}")).collect::<String>() != sum {
            let _ = std::fs::remove_file(&new);
            return Err(EngineError::ChecksumMismatch.into());
        }
        if packed {
            let name = to.file_name().unwrap_or_default().to_string_lossy().into_owned();
            std::fs::write(&new, unpack(data, &name)?).map_err(EngineError::from)?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755)).map_err(EngineError::from)?;
        }
        Ok(std::fs::rename(new, to).map_err(EngineError::from)?)
    };
    tokio::task::spawn_blocking(work).await.map_err(|e| ServiceError::Invalid(e.to_string()))?
}

fn unpack(data: Vec<u8>, name: &str) -> Result<Vec<u8>> {
    let bad = |_| failed("site_failed", "the fetched file could not be opened");
    let mut all = zip::ZipArchive::new(Cursor::new(data)).map_err(bad)?;
    let mut out = vec![];
    all.by_name(name).map_err(bad)?.take(500 << 20).read_to_end(&mut out).map_err(EngineError::from)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trusts_only_a_complete_answer() {
        let sum = "a".repeat(64);
        let answer = |tag: &str, digest: &str| {
            serde_json::json!({"tag_name": tag, "assets": [{"name": "x"}, {"name": "yt-dlp_macos", "digest": digest}]})
                .to_string()
                .into_bytes()
        };
        let good = format!("sha256:{sum}");
        assert_eq!(newest(&answer("2026.12.12", &good), "yt-dlp_macos"), Some(("2026.12.12".into(), sum)));
        for (tag, digest) in
            [("../../evil", &*good), ("2026.12.12", "sha256:short"), ("2026.12.12", "md5:1"), ("", &good)]
        {
            assert_eq!(newest(&answer(tag, digest), "yt-dlp_macos"), None, "{tag} {digest}");
        }
        assert_eq!(newest(&answer("1", &good), "other"), None);
    }

    #[tokio::test]
    async fn a_changed_file_is_never_placed() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("yt-dlp");
        let r = place(b"changed".to_vec(), &"0".repeat(64), &to, false).await;
        assert_eq!(r.unwrap_err().code(), "checksum_mismatch");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
