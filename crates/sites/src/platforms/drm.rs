use crate::{Access, Site, path, plain};
use url::Url;

/// Services that protect their videos with DRM.
pub struct DrmService {
    pub id: &'static str,
    pub name: &'static str,
    pub hosts: &'static [&'static str],
}

impl Site for DrmService {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> &'static str {
        self.name
    }
    fn hosts(&self) -> &'static [&'static str] {
        self.hosts
    }
    fn access(&self) -> Access {
        Access::Drm
    }
    fn message(&self) -> &'static str {
        "This service protects its videos with DRM, so the app cannot save them. Use the download button in the service's own app."
    }
    fn video(&self, url: &Url) -> Option<String> {
        match path(url)[..] {
            ["watch" | "title", id] if self.id == "netflix" => {
                plain(id).map(|id| format!("https://www.netflix.com/title/{id}"))
            }
            _ => None,
        }
    }
}
