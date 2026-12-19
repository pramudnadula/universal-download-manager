//! API keys live in the system's password store, never in the app's database.

use crate::AssistError;
use keyring::Entry;

const SERVICE: &str = "org.udm.desktop";

fn entry(name: &str) -> Result<Entry, AssistError> {
    Entry::new(SERVICE, name).map_err(|_| AssistError::Secrets)
}
pub fn save(name: &str, secret: &str) -> Result<(), AssistError> {
    entry(name)?.set_password(secret).map_err(|_| AssistError::Secrets)
}
pub fn load(name: &str) -> Result<String, AssistError> {
    entry(name)?.get_password().map_err(|_| AssistError::MissingKey)
}
/// Removing a key that does not exist is fine.
pub fn remove(name: &str) {
    if let Ok(e) = entry(name) {
        let _ = e.delete_credential();
    }
}
