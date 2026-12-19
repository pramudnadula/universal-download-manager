//! Started by the browser. It only passes messages between the extension and
//! the app, and has no other abilities.

#[cfg(unix)]
#[tokio::main(flavor = "current_thread")]
async fn main() {
    use tokio::net::UnixStream;
    use udm_link::{
        protocol::{ErrorCode, Reply},
        read_frame, write_frame,
    };

    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(client) = host::caller(&args) else {
        eprintln!("This program is started by a web browser.");
        std::process::exit(2);
    };
    let (mut input, mut output) = (tokio::io::stdin(), tokio::io::stdout());
    let mut app: Option<UnixStream> = None;
    while let Ok(Some(message)) = read_frame(&mut input).await {
        // Try again on every message, because the app may have started since.
        if app.is_none() {
            app = host::connect(&client).await;
        }
        let mut reply = None;
        if let Some(socket) = &mut app
            && write_frame(socket, &message).await.is_ok()
        {
            reply = read_frame(socket).await.ok().flatten();
        }
        let reply = reply.unwrap_or_else(|| {
            app = None;
            let id = serde_json::from_slice::<serde_json::Value>(&message).unwrap_or_default();
            Reply::error(id["requestId"].as_str().unwrap_or_default(), ErrorCode::AppNotRunning).to_bytes()
        });
        if write_frame(&mut output, &reply).await.is_err() {
            return;
        }
    }
    // Waiting input would otherwise keep the process alive.
    std::process::exit(0);
}

#[cfg(unix)]
mod host {
    use tokio::net::UnixStream;
    use udm_link::{protocol::Client, socket_path, write_frame};

    /// Chromium passes the extension's address. Firefox passes the manifest
    /// path, then the extension id.
    pub fn caller(args: &[String]) -> Option<Client> {
        let first = args.first()?;
        if let Some(id) = first.strip_prefix("chrome-extension://") {
            return Some(Client { browser: "chromium".into(), extension_id: id.trim_end_matches('/').into() });
        }
        Some(Client { browser: "firefox".into(), extension_id: args.get(1)?.clone() })
    }

    pub async fn connect(client: &Client) -> Option<UnixStream> {
        let mut s = UnixStream::connect(socket_path()?).await.ok()?;
        write_frame(&mut s, &serde_json::to_vec(client).ok()?).await.ok()?;
        Some(s)
    }
}

#[cfg(not(unix))]
fn main() {
    eprintln!("The browser connection is not available on Windows yet.");
    std::process::exit(2);
}
