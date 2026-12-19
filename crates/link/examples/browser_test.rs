//! The real app without a window, for the extension's browser tests. It accepts
//! every extension that connects, so it must never be shipped or used otherwise.
use udm_link::server::Link;
use udm_service::{Service, Store};

// Usage: browser_test <folder> <address of the test website> <its certificate>

#[tokio::main]
async fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("a folder for the test data"));
    let address = std::env::args().nth(2).expect("an address").parse().unwrap();
    let certificate = std::fs::read(std::env::args().nth(3).expect("a certificate")).unwrap();
    udm_engine::test_site::set(address, &certificate).unwrap();
    let store = Store::open(&dir.join("app.db")).unwrap();
    let service = Service::start(store, &dir.join("downloads"), Default::default()).unwrap();
    service.use_tools(&dir.join("tools")).unwrap();
    // The test puts the programs there itself, so nothing is fetched.
    if dir.join("tools/yt-dlp").exists() && dir.join("tools/deno").exists() {
        service.turn_tools(true).await.unwrap();
    }
    let link = Link::start(service, &dir.join("link.sock")).unwrap();
    println!("ready");
    loop {
        for client in link.waiting() {
            link.decide(&client, true).unwrap();
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}
