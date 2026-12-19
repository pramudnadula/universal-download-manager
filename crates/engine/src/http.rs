use crate::{EngineError, error::Blocked};
use percent_encoding::percent_decode_str;
use reqwest::{
    Client, RequestBuilder, Response, StatusCode,
    dns::{Addrs, Name, Resolve, Resolving},
    header::{self, HeaderMap},
    redirect::Policy,
};
use std::{net::SocketAddr, sync::Arc, time::Duration};
use udm_core::{
    Validator,
    names::safe_file_name,
    policy::{is_private_host, is_private_ip},
};
use url::Url;

/// What the server said about a file before the download starts.
#[derive(Debug, Clone)]
pub struct Meta {
    pub total: Option<u64>,
    pub ranges: bool,
    pub validator: Option<Validator>,
    pub file_name: String,
    pub content_type: Option<String>,
}

/// A website on this computer that stands for every name under `.test`. The
/// names are reserved for tests, so no real website is affected.
#[cfg(feature = "test-site")]
pub mod test_site {
    use std::{net::SocketAddr, sync::OnceLock};
    static SITE: OnceLock<(SocketAddr, reqwest::Certificate)> = OnceLock::new();

    /// Call it before the engine starts.
    pub fn set(address: SocketAddr, certificate: &[u8]) -> Result<(), reqwest::Error> {
        let _ = SITE.set((address, reqwest::Certificate::from_pem(certificate)?));
        Ok(())
    }
    pub(super) fn get() -> Option<&'static (SocketAddr, reqwest::Certificate)> {
        SITE.get()
    }
}

/// Looks up names and drops private results, so a public name cannot point the
/// app at the user's own network. The connection uses exactly these addresses.
struct PublicOnly;
impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            #[cfg(feature = "test-site")]
            if let Some((site, _)) = test_site::get().filter(|_| name.as_str().ends_with(".test")) {
                return Ok(Box::new(std::iter::once(*site)) as Addrs);
            }
            let all = tokio::net::lookup_host((name.as_str(), 0)).await?;
            let public: Vec<SocketAddr> = all.filter(|a| !is_private_ip(a.ip())).collect();
            if public.is_empty() {
                return Err(Blocked::Private.into());
            }
            Ok(Box::new(public.into_iter()) as Addrs)
        })
    }
}

pub(crate) fn client(allow_private: bool) -> Result<Client, reqwest::Error> {
    let redirects = Policy::custom(move |next| {
        let blocked = if next.previous().len() > 10 || !matches!(next.url().scheme(), "http" | "https") {
            Some(Blocked::Redirect)
        } else if next.url().scheme() == "http" && next.previous().last().is_some_and(|u| u.scheme() == "https") {
            Some(Blocked::Insecure)
        } else if !allow_private && is_private_host(next.url()) {
            Some(Blocked::Private)
        } else {
            None
        };
        match blocked {
            Some(b) => next.error(b),
            None => next.follow(),
        }
    });
    let builder = Client::builder()
        .user_agent(concat!("UniversalDownloadManager/", env!("CARGO_PKG_VERSION")))
        .redirect(redirects)
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(45))
        .referer(false)
        // Separate connections are the point of splitting a file.
        .http1_only();
    #[cfg(feature = "test-site")]
    let builder = match test_site::get() {
        Some((_, cert)) => builder.tls_certs_merge([cert.clone()]),
        None => builder,
    };
    if allow_private { builder } else { builder.dns_resolver(Arc::new(PublicOnly)) }.build()
}

pub(crate) fn with_referer(r: RequestBuilder, page: Option<&str>) -> RequestBuilder {
    match page {
        Some(p) => r.header(header::REFERER, p),
        None => r,
    }
}

pub(crate) fn check_status(r: &Response) -> Result<(), EngineError> {
    let s = r.status();
    match s {
        _ if s.is_success() => Ok(()),
        StatusCode::UNAUTHORIZED | StatusCode::PAYMENT_REQUIRED | StatusCode::PROXY_AUTHENTICATION_REQUIRED => {
            Err(EngineError::LoginRequired)
        }
        StatusCode::FORBIDDEN => Err(EngineError::Forbidden),
        StatusCode::NOT_FOUND | StatusCode::GONE => Err(EngineError::NotFound),
        StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE => {
            Err(EngineError::Busy { retry_after: retry_after(r.headers()) })
        }
        _ => Err(EngineError::Status(s.as_u16())),
    }
}

fn retry_after(h: &HeaderMap) -> Option<Duration> {
    let v = text(h, header::RETRY_AFTER)?;
    match v.parse() {
        Ok(secs) => Some(Duration::from_secs(secs)),
        Err(_) => httpdate::parse_http_date(v).ok()?.duration_since(std::time::SystemTime::now()).ok(),
    }
}

pub(crate) fn text(h: &HeaderMap, name: header::HeaderName) -> Option<&str> {
    h.get(name)?.to_str().ok().map(str::trim)
}

/// `bytes 0-99/1000` becomes `(0, 99, Some(1000))`.
pub(crate) fn content_range(h: &HeaderMap) -> Option<(u64, u64, Option<u64>)> {
    let (range, total) = text(h, header::CONTENT_RANGE)?.strip_prefix("bytes ")?.split_once('/')?;
    let (a, b) = range.split_once('-')?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?, total.trim().parse().ok()))
}

/// Only strong validators are safe for joining byte ranges.
pub(crate) fn validator(h: &HeaderMap) -> Option<Validator> {
    if let Some(e) = text(h, header::ETAG).filter(|e| e.starts_with('"') && e.len() > 2) {
        return Some(Validator::Etag(e.into()));
    }
    let lm = text(h, header::LAST_MODIFIED)?;
    let modified = httpdate::parse_http_date(lm).ok()?;
    let sent = httpdate::parse_http_date(text(h, header::DATE)?).ok()?;
    // A file changed within the last minute may change again in the same second.
    (sent.duration_since(modified).ok()? >= Duration::from_secs(60)).then(|| Validator::LastModified(lm.into()))
}

/// Asks for one byte. If the server ignores ranges, its full answer is returned
/// too, so a link that works only once is not wasted.
pub(crate) async fn probe(ask: RequestBuilder, url: &Url) -> Result<(Meta, Option<Response>), EngineError> {
    let r = ask.header(header::RANGE, "bytes=0-0").header(header::ACCEPT_ENCODING, "identity").send().await?;
    let empty = r.status() == StatusCode::RANGE_NOT_SATISFIABLE
        && text(r.headers(), header::CONTENT_RANGE) == Some("bytes */0");
    if !empty {
        check_status(&r)?;
    }
    let h = r.headers();
    let content_type =
        text(h, header::CONTENT_TYPE).map(|t| t.split(';').next().unwrap_or(t).trim().to_ascii_lowercase());
    let file_name = file_name(h, r.url(), url);
    let page = matches!(content_type.as_deref(), Some("text/html" | "application/xhtml+xml"));
    if page && !names_a_page(url) && disposition(h).is_none() {
        return Err(EngineError::UnexpectedPage);
    }
    let partial = r.status() == StatusCode::PARTIAL_CONTENT;
    let total = if empty {
        Some(0)
    } else if partial {
        match content_range(h) {
            Some((0, 0, total)) => total,
            _ => return Err(EngineError::BadRange),
        }
    } else {
        r.content_length()
    };
    let validator = validator(h);
    let meta = Meta {
        total,
        // Without a validator, parts from two versions could be mixed.
        ranges: partial && total.is_some() && validator.is_some(),
        validator,
        file_name,
        content_type,
    };
    Ok((meta, (!partial && !empty).then_some(r)))
}

/// A web page is saved only when the link itself names one.
fn names_a_page(url: &Url) -> bool {
    let Some((_, ext)) = url.path().rsplit_once('.') else { return false };
    matches!(ext.to_ascii_lowercase().as_str(), "html" | "htm" | "xhtml")
}

fn file_name(h: &HeaderMap, final_url: &Url, asked: &Url) -> String {
    let from_url = |u: &Url| {
        let last = u.path_segments()?.next_back()?;
        (!last.is_empty()).then(|| percent_decode_str(last).decode_utf8_lossy().into_owned())
    };
    let name = disposition(h)
        .or_else(|| from_url(final_url).filter(|n| n.contains('.')))
        .or_else(|| from_url(asked))
        .unwrap_or_default();
    safe_file_name(&name)
}

/// Reads the name from `Content-Disposition`, preferring the encoded form.
fn disposition(h: &HeaderMap) -> Option<String> {
    let raw = String::from_utf8_lossy(h.get(header::CONTENT_DISPOSITION)?.as_bytes()).into_owned();
    let mut plain = None;
    for part in split_params(&raw).into_iter().skip(1) {
        let Some((k, v)) = part.split_once('=') else { continue };
        let v = v.trim();
        match k.trim().to_ascii_lowercase().as_str() {
            "filename*" => {
                let mut bits = v.splitn(3, '\'');
                let (charset, _, value) = (bits.next()?, bits.next(), bits.next());
                if let Some(value) = value.filter(|_| charset.eq_ignore_ascii_case("utf-8"))
                    && let Ok(name) = percent_decode_str(value).decode_utf8()
                {
                    return Some(name.into_owned());
                }
            }
            "filename" => {
                let inner = v.strip_prefix('"').and_then(|v| v.strip_suffix('"'));
                plain = Some(inner.map_or_else(|| v.to_string(), |q| q.replace("\\\"", "\"")));
            }
            _ => {}
        }
    }
    plain.filter(|p| !p.is_empty())
}

/// Splits on `;` outside quotes.
fn split_params(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted, mut escaped) = (vec![], String::new(), false, false);
    for c in s.chars() {
        match c {
            ';' if !quoted => out.push(std::mem::take(&mut cur)),
            _ => {
                if c == '"' && !escaped {
                    quoted = !quoted;
                }
                cur.push(c);
            }
        }
        escaped = c == '\\' && !escaped;
    }
    out.push(cur);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cd(v: &str) -> Option<String> {
        let mut h = HeaderMap::new();
        h.insert(header::CONTENT_DISPOSITION, header::HeaderValue::from_bytes(v.as_bytes()).unwrap());
        disposition(&h)
    }

    #[test]
    fn reads_names_from_headers() {
        assert_eq!(cd("attachment; filename=\"a; b.zip\"").as_deref(), Some("a; b.zip"));
        assert_eq!(cd("attachment; filename=x.zip; filename*=UTF-8''na%C3%AFve.zip").as_deref(), Some("naïve.zip"));
        assert_eq!(cd("attachment; filename=plain.zip").as_deref(), Some("plain.zip"));
        assert_eq!(cd("inline"), None);
    }

    #[test]
    fn weak_or_fresh_validators_are_not_used() {
        let mut h = HeaderMap::new();
        h.insert(header::ETAG, "W/\"1\"".parse().unwrap());
        assert_eq!(validator(&h), None);
        h.insert(header::LAST_MODIFIED, "Wed, 21 Oct 2026 07:28:00 GMT".parse().unwrap());
        h.insert(header::DATE, "Wed, 21 Oct 2026 07:28:30 GMT".parse().unwrap());
        assert_eq!(validator(&h), None);
        h.insert(header::DATE, "Wed, 21 Oct 2026 07:30:30 GMT".parse().unwrap());
        assert!(matches!(validator(&h), Some(Validator::LastModified(_))));
        h.insert(header::ETAG, "\"s\"".parse().unwrap());
        assert!(matches!(validator(&h), Some(Validator::Etag(_))));
    }
}
