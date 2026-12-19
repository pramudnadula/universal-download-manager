//! The real app without a window, for the extension's browser tests. It accepts
//! every extension that connects, so it must never be shipped or used otherwise.
use udm_link::server::Link;
use udm_service::{Service, Store};

#[tokio::main]
async fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("a folder for the test data"));
    let store = Store::open(&dir.join("app.db")).unwrap();
    let service = Service::start(store, &dir.join("downloads"), Default::default()).unwrap();
    let link = Link::start(service, &dir.join("link.sock")).unwrap();
    println!("ready");
    loop {
        for client in link.waiting() {
            link.decide(&client, true).unwrap();
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}
