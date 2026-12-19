//! Serves sample files on this computer for trying the app by hand.
//! Usage: udm-testserver PORT FOLDER

use std::time::Duration;
use udm_testserver::{Resource, TestServer, sample};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let port = args.first().and_then(|p| p.parse().ok()).unwrap_or(8099);
    let web = TestServer::start_on(port).await;
    for e in args.get(1).and_then(|f| std::fs::read_dir(f).ok()).into_iter().flatten().flatten() {
        if let Ok(body) = std::fs::read(e.path()) {
            let name = e.file_name().to_string_lossy().into_owned();
            let mut r = Resource::new(body);
            if name.ends_with(".html") {
                r.content_type = "text/html".into();
            }
            web.put(&format!("/{name}"), r);
        }
    }
    let mut slow = Resource::new(sample(40_000_000, 1));
    slow.block_delay = Duration::from_millis(5);
    web.put("/slow.zip", slow);
    web.put("/quick.zip", Resource::new(sample(5_000_000, 2)));
    println!("ready {}", web.addr);
    std::future::pending::<()>().await
}
