mod dailymotion;
mod drm;
mod facebook;
mod instagram;
mod reddit;
mod tiktok;
mod twitch;
mod vimeo;
mod x;
mod youtube;

use crate::Site;
use drm::DrmService;

pub const ALL: &[&dyn Site] = &[
    &youtube::YouTube,
    &dailymotion::Dailymotion,
    &vimeo::Vimeo,
    &facebook::Facebook,
    &instagram::Instagram,
    &tiktok::TikTok,
    &x::X,
    &twitch::Twitch,
    &reddit::Reddit,
    &DrmService { id: "netflix", name: "Netflix", hosts: &["netflix.com"] },
    &DrmService { id: "primevideo", name: "Prime Video", hosts: &["primevideo.com"] },
    &DrmService { id: "disneyplus", name: "Disney+", hosts: &["disneyplus.com"] },
];
