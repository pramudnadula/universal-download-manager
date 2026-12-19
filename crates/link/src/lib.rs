//! The private connection between browser extensions and the app.
//!
//! Browser extension <-> `udm-host` (started by the browser) <-> app.
//! There is no network port. The app listens on a local socket, or a named pipe
//! on Windows, that only the same system user can open. Each extension also
//! needs the user's approval.

pub mod protocol;
pub mod register;
pub mod server;
pub mod transport;

use std::{io, path::PathBuf};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const APP_ID: &str = "org.udm.desktop";
pub const HOST_NAME: &str = "org.udm.host";
/// Extension messages are small. Larger ones are refused.
pub const MAX_MESSAGE: usize = 64 * 1024;

/// The app's data folder. The app and the host must agree on it.
pub fn data_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("UDM_DATA_DIR") {
        return Some(d.into());
    }
    if cfg!(windows) {
        return Some(PathBuf::from(std::env::var_os("APPDATA")?).join(APP_ID));
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    if cfg!(target_os = "macos") {
        return Some(home.join("Library/Application Support").join(APP_ID));
    }
    let base = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    Some(base.unwrap_or_else(|| home.join(".local/share")).join(APP_ID))
}

/// On Windows no such file exists, but the pipe is named after this path.
pub fn socket_path() -> Option<PathBuf> {
    data_dir().map(|d| d.join("link.sock"))
}

/// Reads one message: a 4-byte length in the computer's byte order, then JSON.
/// Browsers use the same format. `None` means the other side closed.
pub async fn read_frame(r: &mut (impl AsyncRead + Unpin)) -> io::Result<Option<Vec<u8>>> {
    let mut len = [0u8; 4];
    match r.read_exact(&mut len).await {
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        other => other?,
    };
    let len = u32::from_ne_bytes(len) as usize;
    if len > MAX_MESSAGE {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "message is too large"));
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body).await?;
    Ok(Some(body))
}

pub async fn write_frame(w: &mut (impl AsyncWrite + Unpin), body: &[u8]) -> io::Result<()> {
    let mut out = (body.len() as u32).to_ne_bytes().to_vec();
    out.extend_from_slice(body);
    w.write_all(&out).await?;
    w.flush().await
}
