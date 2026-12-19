//! Decides whether a download may start. This is the only place that can create
//! an [`ApprovedJob`], so no engine can run something that was never checked.

use crate::{DownloadId, DownloadKind};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use url::{Host, Url};

pub const POLICY_VERSION: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Ok,
    DrmProtected,
    EncryptedStream,
    LiveStream,
    LoginOrPaywall,
    SiteNotPermitted,
    SiteNotAuthorised,
    PrivateAddress,
    ExpiredLink,
    UnsupportedFormat,
    UnrecognisedManifest,
}

impl Reason {
    pub fn code(self) -> &'static str {
        match self {
            Reason::Ok => "ok",
            Reason::DrmProtected => "drm_protected",
            Reason::EncryptedStream => "encrypted_stream",
            Reason::LiveStream => "live_stream",
            Reason::LoginOrPaywall => "login_or_paywall",
            Reason::SiteNotPermitted => "site_not_permitted",
            Reason::SiteNotAuthorised => "site_not_authorised",
            Reason::PrivateAddress => "private_address",
            Reason::ExpiredLink => "expired_link",
            Reason::UnsupportedFormat => "unsupported_format",
            Reason::UnrecognisedManifest => "unrecognised_manifest",
        }
    }

    /// Plain explanation shown to the user.
    pub fn message(self) -> &'static str {
        match self {
            Reason::Ok => "This download is allowed.",
            Reason::DrmProtected => {
                "This media is protected by DRM. The app does not download or decrypt protected media."
            }
            Reason::EncryptedStream => {
                "This stream is encrypted. The app only downloads streams that are not encrypted."
            }
            Reason::LiveStream => "This is a live stream. Only finished, on-demand media is supported.",
            Reason::LoginOrPaywall => "The site requires you to sign in or pay before this file can be downloaded.",
            Reason::SiteNotPermitted => "You have blocked downloads from this site.",
            Reason::SiteNotAuthorised => "This website does not let other apps save its videos.",
            Reason::PrivateAddress => {
                "This address is on your own computer or local network. Continue only if you trust it."
            }
            Reason::ExpiredLink => "This link has expired. Open the page again to get a new link.",
            Reason::UnsupportedFormat => "This type of link is not supported.",
            Reason::UnrecognisedManifest => {
                "The app could not confirm that this stream is unprotected, so it was not downloaded."
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protection {
    Widevine,
    Fairplay,
    Playready,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Allowed,
    NeedsConfirmation,
    Refused,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Verdict {
    pub decision: Decision,
    pub reason: Reason,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protection: Option<Protection>,
    pub policy_version: u32,
    pub message: String,
}

impl Verdict {
    fn new(decision: Decision, reason: Reason, protection: Option<Protection>) -> Self {
        Self { decision, reason, protection, policy_version: POLICY_VERSION, message: reason.message().into() }
    }
    pub fn allowed() -> Self {
        Self::new(Decision::Allowed, Reason::Ok, None)
    }
    pub fn refused(reason: Reason) -> Self {
        Self::new(Decision::Refused, reason, None)
    }
    pub fn drm(protection: Protection) -> Self {
        Self::new(Decision::Refused, Reason::DrmProtected, Some(protection))
    }
    pub fn confirm(reason: Reason) -> Self {
        Self::new(Decision::NeedsConfirmation, reason, None)
    }
    pub fn is_allowed(&self) -> bool {
        self.decision == Decision::Allowed
    }
}

/// Something a person, browser extension or plugin asks to download.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Candidate {
    pub url: String,
    pub kind: DownloadKind,
    #[serde(default)]
    pub page_origin: Option<String>,
    #[serde(default)]
    pub suggested_name: Option<String>,
    /// The video's title on the page, used to name the file.
    #[serde(default)]
    pub title: Option<String>,
    /// The page asked the browser for DRM playback.
    #[serde(default)]
    pub encrypted_media_seen: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PolicyContext {
    /// The user confirmed a local-network address for this one request.
    pub private_address_confirmed: bool,
    /// Hosts the user has blocked. Subdomains are blocked too.
    pub blocked_hosts: Vec<String>,
    /// Set when a website is known not to allow this download, with the
    /// explanation for the user.
    pub not_authorised: Option<String>,
}

/// Proof that a candidate passed the policy. Its fields are private on purpose.
#[derive(Debug, Clone)]
pub struct ApprovedJob {
    id: DownloadId,
    url: Url,
    kind: DownloadKind,
    allow_private: bool,
    referer: Option<String>,
}

impl ApprovedJob {
    pub fn id(&self) -> DownloadId {
        self.id
    }
    pub fn url(&self) -> &Url {
        &self.url
    }
    pub fn kind(&self) -> DownloadKind {
        self.kind
    }
    pub fn allow_private(&self) -> bool {
        self.allow_private
    }
    /// The website the media was found on, without the page's address.
    pub fn referer(&self) -> Option<&str> {
        self.referer.as_deref()
    }
}

pub fn evaluate(c: &Candidate, ctx: &PolicyContext) -> Verdict {
    check(c, ctx).map_or_else(|v| v, |_| Verdict::allowed())
}

pub fn approve(id: DownloadId, c: &Candidate, ctx: &PolicyContext) -> Result<ApprovedJob, Verdict> {
    let url = check(c, ctx)?;
    let referer = referer(c.page_origin.as_deref(), &url);
    Ok(ApprovedJob { id, url, kind: c.kind, allow_private: ctx.private_address_confirmed, referer })
}

/// What a browser sends by default to another website: scheme and host only,
/// and nothing from a secure page to an insecure address.
fn referer(page: Option<&str>, url: &Url) -> Option<String> {
    let page = Url::parse(page?).ok().filter(|p| matches!(p.scheme(), "http" | "https") && p.host().is_some())?;
    (page.scheme() == "http" || url.scheme() == "https").then(|| format!("{}/", page.origin().ascii_serialization()))
}

/// Parts of a link that only prove access for a while. The browser extension
/// uses the same list.
const SIGNING: [&str; 10] =
    ["expire", "expires", "exp", "signature", "sig", "policy", "key-pair-id", "hdnts", "hdnea", "hmac"];

/// The same media keeps its key when the website only renews its link.
pub fn media_key(url: &str) -> String {
    let Ok(mut u) = Url::parse(url) else { return url.into() };
    u.set_fragment(None);
    let keep: Vec<(String, String)> = u
        .query_pairs()
        .filter(|(k, _)| {
            let k = k.to_ascii_lowercase();
            !SIGNING.contains(&k.as_str()) && !k.starts_with("x-amz-") && !k.starts_with("x-goog-")
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    u.set_query(None);
    if !keep.is_empty() {
        u.query_pairs_mut().extend_pairs(keep);
    }
    u.into()
}

fn check(c: &Candidate, ctx: &PolicyContext) -> Result<Url, Verdict> {
    let url = Url::parse(&c.url).map_err(|_| Verdict::refused(Reason::UnsupportedFormat))?;
    if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
        return Err(Verdict::refused(Reason::UnsupportedFormat));
    }
    // Credentials in links end up in logs and databases, so they are not accepted.
    if !url.username().is_empty() || url.password().is_some() {
        return Err(Verdict::refused(Reason::UnsupportedFormat));
    }
    let host = url.host_str().unwrap_or_default().trim_end_matches('.').to_ascii_lowercase();
    let blocked = ctx.blocked_hosts.iter().any(|b| {
        let b = b.trim().trim_end_matches('.').to_ascii_lowercase();
        !b.is_empty() && (host == b || host.ends_with(&format!(".{b}")))
    });
    if blocked {
        return Err(Verdict::refused(Reason::SiteNotPermitted));
    }
    if DRM_SERVICES.contains(&host.strip_prefix("www.").unwrap_or(&host)) {
        return Err(Verdict::drm(Protection::Unknown));
    }
    // A page that uses DRM may also offer ordinary files, such as a PDF. Only
    // media is refused because of the page's DRM signal.
    if c.encrypted_media_seen && (c.kind != DownloadKind::File || looks_like_media(&url)) {
        return Err(Verdict::drm(Protection::Unknown));
    }
    if let Some(message) = &ctx.not_authorised {
        return Err(Verdict { message: message.clone(), ..Verdict::refused(Reason::SiteNotAuthorised) });
    }
    if is_private_host(&url) && !ctx.private_address_confirmed {
        return Err(Verdict::confirm(Reason::PrivateAddress));
    }
    Ok(url)
}

/// Services whose main site offers only DRM-protected video. Their other hosts,
/// such as help pages, are not included. This gives a clear answer early; media
/// from any other site is still checked before it is downloaded.
const DRM_SERVICES: [&str; 3] = ["netflix.com", "primevideo.com", "disneyplus.com"];

pub fn looks_like_media(url: &Url) -> bool {
    const MEDIA: [&str; 14] =
        ["mp4", "m4v", "m4s", "m4a", "webm", "mkv", "mov", "ts", "mp3", "aac", "ogg", "flac", "m3u8", "mpd"];
    url.path().rsplit_once('.').is_some_and(|(_, ext)| MEDIA.contains(&ext.to_ascii_lowercase().as_str()))
}

/// True for addresses written directly in the link. Names are checked again
/// after DNS lookup by the engine.
pub fn is_private_host(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => is_private_ip(IpAddr::V4(ip)),
        Some(Host::Ipv6(ip)) => is_private_ip(IpAddr::V6(ip)),
        Some(Host::Domain(d)) => {
            let d = d.trim_end_matches('.').to_ascii_lowercase();
            d == "localhost" || d.ends_with(".localhost") || d.ends_with(".local") || d.ends_with(".internal")
        }
        None => true,
    }
}

/// Anything that is not an ordinary public address counts as private.
pub fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => private_v4(ip),
        IpAddr::V6(ip) => private_v6(ip),
    }
}

fn private_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || a == 0
        || (a == 100 && (64..128).contains(&b)) // carrier-grade NAT
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (b == 18 || b == 19)) // benchmarking
        || a >= 224 // multicast, reserved and broadcast
}

fn private_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    if let Some(v4) = ip.to_ipv4_mapped() {
        return private_v4(v4);
    }
    // NAT64 and 6to4 addresses carry an IPv4 address inside them.
    if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return private_v4(embedded_v4(s[6], s[7]));
    }
    if s[0] == 0x2002 {
        return private_v4(embedded_v4(s[1], s[2]));
    }
    // Only 2000::/3 is public unicast; documentation ranges are excluded.
    (s[0] & 0xe000) != 0x2000 || (s[0] == 0x2001 && s[1] == 0x0db8)
}

fn embedded_v4(hi: u16, lo: u16) -> Ipv4Addr {
    let [a, b] = hi.to_be_bytes();
    let [c, d] = lo.to_be_bytes();
    Ipv4Addr::new(a, b, c, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(url: &str) -> Candidate {
        Candidate {
            url: url.into(),
            kind: DownloadKind::File,
            page_origin: None,
            suggested_name: None,
            title: None,
            encrypted_media_seen: false,
        }
    }
    fn reason(c: &Candidate) -> Reason {
        evaluate(c, &PolicyContext::default()).reason
    }

    #[test]
    fn allows_ordinary_links() {
        assert!(evaluate(&file("https://example.com/a.zip"), &PolicyContext::default()).is_allowed());
    }

    #[test]
    fn refuses_other_schemes_and_embedded_passwords() {
        for u in ["file:///etc/passwd", "ftp://example.com/a", "javascript:1", "https://u:p@example.com/a", "nonsense"]
        {
            assert_eq!(reason(&file(u)), Reason::UnsupportedFormat, "{u}");
        }
    }

    #[test]
    fn drm_signal_refuses_media_even_after_confirmation() {
        let ctx = PolicyContext { private_address_confirmed: true, ..Default::default() };
        for (url, kind) in [
            ("https://example.com/master.m3u8", DownloadKind::Hls),
            ("https://example.com/a.mpd", DownloadKind::Dash),
            ("https://example.com/video.MP4?x=1", DownloadKind::File),
        ] {
            let c = Candidate { kind, encrypted_media_seen: true, ..file(url) };
            let v = approve(DownloadId::new(), &c, &ctx).unwrap_err();
            assert_eq!((v.decision, v.reason), (Decision::Refused, Reason::DrmProtected));
        }
        let pdf = Candidate { encrypted_media_seen: true, ..file("https://example.com/help.pdf") };
        assert!(evaluate(&pdf, &ctx).is_allowed());
    }

    #[test]
    fn drm_services_are_refused_with_the_reason() {
        for u in
            ["https://www.netflix.com/watch/1?trackId=2", "https://NETFLIX.com./title/1", "https://www.disneyplus.com/"]
        {
            assert_eq!(reason(&file(u)), Reason::DrmProtected, "{u}");
        }
        for u in ["https://help.netflix.com/guide.pdf", "https://notnetflix.com/a", "https://netflix.com.example.com/a"]
        {
            assert_eq!(reason(&file(u)), Reason::Ok, "{u}");
        }
    }

    #[test]
    fn private_addresses_need_confirmation() {
        for u in [
            "http://127.0.0.1/a",
            "http://2130706433/a",
            "http://0x7f.1/a",
            "http://localhost/a",
            "http://10.1.2.3/a",
            "http://169.254.169.254/a",
            "http://[::1]/a",
            "http://[::ffff:192.168.0.1]/a",
            "http://[fd00::1]/a",
            "http://[64:ff9b::7f00:1]/a",
            "http://[2002:7f00:1::]/a",
            "http://printer.local/a",
            "http://localhost./a",
        ] {
            let v = evaluate(&file(u), &PolicyContext::default());
            assert_eq!((v.decision, v.reason), (Decision::NeedsConfirmation, Reason::PrivateAddress), "{u}");
        }
        assert!(!is_private_ip("8.8.8.8".parse().unwrap()));
        assert!(!is_private_ip("2606:4700::1111".parse().unwrap()));
    }

    #[test]
    fn blocked_hosts_include_subdomains_only() {
        let ctx = PolicyContext { blocked_hosts: vec!["Example.com".into()], ..Default::default() };
        assert_eq!(evaluate(&file("https://cdn.example.com/a"), &ctx).reason, Reason::SiteNotPermitted);
        assert_eq!(evaluate(&file("https://example.com./a"), &ctx).reason, Reason::SiteNotPermitted);
        assert!(evaluate(&file("https://notexample.com/a"), &ctx).is_allowed());
    }

    #[test]
    fn a_website_learns_only_the_page_s_origin() {
        let job = |page: Option<&str>, url: &str| {
            let c = Candidate { page_origin: page.map(Into::into), ..file(url) };
            approve(DownloadId::new(), &c, &PolicyContext::default()).unwrap().referer().map(String::from)
        };
        assert_eq!(job(Some("https://a.b/private?user=me"), "https://c.d/v.mp4").as_deref(), Some("https://a.b/"));
        assert_eq!(job(Some("https://a.b"), "http://c.d/v.mp4"), None);
        assert_eq!(job(Some("file:///home/me"), "https://c.d/v.mp4"), None);
        assert_eq!(job(None, "https://c.d/v.mp4"), None);
    }

    #[test]
    fn a_renewed_link_is_the_same_media() {
        let same = |a: &str, b: &str| media_key(a) == media_key(b);
        assert!(same("https://a.b/v?id=1&Expires=1&Signature=x", "https://a.b/v?id=1&Expires=2&Signature=y#t"));
        assert!(same("https://a.b/v?X-Amz-Date=1", "https://a.b/v"));
        assert!(!same("https://a.b/v?id=1", "https://a.b/v?id=2") && !same("https://a.b/v", "https://c.b/v"));
    }
}
