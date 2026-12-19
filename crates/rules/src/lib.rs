//! Signed site rules: small data files that turn a page link into the link of
//! the file itself. Rules are data, not programs. Every result still goes
//! through the download policy.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap};
use url::Url;

pub const MAX_PACKAGE: usize = 256 * 1024;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RulesError {
    #[error("this is not a valid rules file")]
    Invalid,
    #[error("the signature does not match, so the file may have been changed")]
    BadSignature,
    #[error("a rule is not valid: {0}")]
    BadRule(String),
    #[error("this update comes from a different publisher")]
    OtherPublisher,
    #[error("the same or a newer version is already installed")]
    NotNewer,
}

/// The file people share. `payload` is kept as text, so the signed bytes are exact.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Package {
    payload: String,
    publisher_key: String,
    signature: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Payload {
    pub id: String,
    pub version: u32,
    pub name: String,
    pub rules: Vec<Rule>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// Such as `https://example.com/{user}/view/{file*}`.
    #[serde(rename = "match")]
    pub pattern: String,
    /// Such as `https://files.example.com/{user}/{file}`.
    pub to: String,
}

/// A package whose signature and rules were checked.
#[derive(Debug, Clone)]
pub struct Verified {
    pub payload: Payload,
    pub publisher_key: String,
    pub sha256: [u8; 32],
    rules: Vec<(Pattern, Target)>,
}

pub fn verify(file: &[u8]) -> Result<Verified, RulesError> {
    if file.len() > MAX_PACKAGE {
        return Err(RulesError::Invalid);
    }
    let p: Package = serde_json::from_slice(file).map_err(|_| RulesError::Invalid)?;
    let key =
        unhex::<32>(&p.publisher_key).and_then(|k| VerifyingKey::from_bytes(&k).ok()).ok_or(RulesError::Invalid)?;
    let signature = Signature::from_bytes(&unhex::<64>(&p.signature).ok_or(RulesError::Invalid)?);
    key.verify_strict(p.payload.as_bytes(), &signature).map_err(|_| RulesError::BadSignature)?;
    let payload: Payload = serde_json::from_str(&p.payload).map_err(|_| RulesError::Invalid)?;
    let plain = |s: &str| {
        !s.is_empty()
            && s.len() <= 64
            && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-.".contains(&b))
    };
    if !plain(&payload.id)
        || payload.name.is_empty()
        || payload.name.len() > 100
        || payload.rules.is_empty()
        || payload.rules.len() > 500
    {
        return Err(RulesError::Invalid);
    }
    let rules = payload.rules.iter().map(compile).collect::<Result<_, _>>()?;
    Ok(Verified {
        payload,
        publisher_key: p.publisher_key.to_ascii_lowercase(),
        sha256: Sha256::digest(file).into(),
        rules,
    })
}

impl Verified {
    /// Every site the rules read from or lead to, for the user to see first.
    pub fn sites(&self) -> Vec<String> {
        self.rules
            .iter()
            .flat_map(|(p, t)| [p.host.clone(), t.host.clone()])
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    /// An update needs the same publisher and a higher version.
    pub fn check_update(&self, installed_key: &str, installed_version: u32) -> Result<(), RulesError> {
        if self.publisher_key != installed_key {
            Err(RulesError::OtherPublisher)
        } else if self.payload.version <= installed_version {
            Err(RulesError::NotNewer)
        } else {
            Ok(())
        }
    }

    pub fn apply(&self, url: &Url) -> Option<Url> {
        self.rules.iter().find_map(|(p, t)| t.fill(&p.read(url)?))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece {
    Text(String),
    Name(String),
    Rest(String),
}
#[derive(Debug, Clone)]
struct Pattern {
    host: String,
    pieces: Vec<Piece>,
}
#[derive(Debug, Clone)]
struct Target {
    host: String,
    template: String,
}

fn compile(r: &Rule) -> Result<(Pattern, Target), RulesError> {
    let bad = || RulesError::BadRule(r.pattern.chars().take(100).collect());
    let split = |s: &str| -> Option<(String, String)> {
        let (host, path) = s.strip_prefix("https://")?.split_once('/')?;
        // The host must be plain text, so a link can never choose it.
        let ok = !host.is_empty()
            && host.contains('.')
            && host.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-".contains(&b));
        ok.then(|| (host.to_string(), path.to_string()))
    };
    let (host, path) = split(&r.pattern).ok_or_else(bad)?;
    let mut names = BTreeSet::new();
    let mut pieces = vec![];
    let parts: Vec<_> = path.split('/').collect();
    for (i, part) in parts.iter().enumerate() {
        let piece = match part.strip_prefix('{').and_then(|p| p.strip_suffix('}')) {
            Some(n) if n.ends_with('*') && i + 1 == parts.len() => Piece::Rest(n.trim_end_matches('*').into()),
            Some(n) => Piece::Name(n.into()),
            None => Piece::Text((*part).into()),
        };
        match &piece {
            Piece::Name(n) | Piece::Rest(n) => {
                if n.is_empty() || !n.bytes().all(|b| b.is_ascii_alphanumeric()) || !names.insert(n.clone()) {
                    return Err(bad());
                }
            }
            Piece::Text(t) if t.contains(['{', '}', '?', '#']) => return Err(bad()),
            Piece::Text(_) => {}
        }
        pieces.push(piece);
    }
    let (to_host, _) = split(&r.to).ok_or_else(bad)?;
    let left = names.iter().fold(r.to.clone(), |t, n| t.replace(&format!("{{{n}}}"), "x"));
    if left.contains(['{', '}']) || Url::parse(&left).is_err() {
        return Err(bad());
    }
    Ok((Pattern { host, pieces }, Target { host: to_host, template: r.to.clone() }))
}

impl Pattern {
    fn read(&self, url: &Url) -> Option<HashMap<String, String>> {
        if url.scheme() != "https" || url.host_str() != Some(&self.host) || url.port().is_some() {
            return None;
        }
        let parts: Vec<_> = url.path_segments()?.collect();
        let mut out = HashMap::new();
        for (i, piece) in self.pieces.iter().enumerate() {
            let part = *parts.get(i)?;
            match piece {
                Piece::Text(t) if t == part => {}
                Piece::Name(n) if !part.is_empty() => drop(out.insert(n.clone(), part.to_string())),
                Piece::Rest(n) => {
                    out.insert(n.clone(), parts[i..].join("/"));
                    return Some(out);
                }
                _ => return None,
            }
        }
        (parts.len() == self.pieces.len()).then_some(out)
    }
}
impl Target {
    fn fill(&self, values: &HashMap<String, String>) -> Option<Url> {
        // One pass, so a value that looks like a name is never filled again.
        let mut out = String::new();
        let mut rest = self.template.as_str();
        while let Some((before, after)) = rest.split_once('{') {
            let (name, tail) = after.split_once('}')?;
            out += before;
            out += values.get(name)?;
            rest = tail;
        }
        let url = Url::parse(&(out + rest)).ok()?;
        (url.host_str() == Some(&self.host)).then_some(url)
    }
}

/// Signs rules. Used by the `udm-rules` tool for publishers.
pub fn sign(payload: &str, secret: &[u8; 32]) -> Result<Vec<u8>, RulesError> {
    let key = SigningKey::from_bytes(secret);
    let p = Package {
        payload: payload.into(),
        publisher_key: hex(key.verifying_key().as_bytes()),
        signature: hex(&key.sign(payload.as_bytes()).to_bytes()),
    };
    let file = serde_json::to_vec_pretty(&p).map_err(|_| RulesError::Invalid)?;
    verify(&file)?;
    Ok(file)
}
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn unhex<const N: usize>(s: &str) -> Option<[u8; N]> {
    let s = s.trim();
    if s.len() != N * 2 || !s.is_ascii() {
        return None;
    }
    let mut out = [0; N];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"{"id":"git-files","version":2,"name":"Git files","rules":[
        {"match":"https://git.example.com/{owner}/{repo}/blob/{path*}","to":"https://raw.example.com/{owner}/{repo}/{path}"}]}"#;
    fn made(p: &str, key: u8) -> Verified {
        verify(&sign(p, &[key; 32]).unwrap()).unwrap()
    }
    fn apply(v: &Verified, u: &str) -> Option<String> {
        v.apply(&Url::parse(u).unwrap()).map(Into::into)
    }

    #[test]
    fn rewrites_only_matching_links() {
        let v = made(GOOD, 1);
        assert_eq!(
            apply(&v, "https://git.example.com/a/b/blob/main/x%20y.zip?raw=1").as_deref(),
            Some("https://raw.example.com/a/b/main/x%20y.zip")
        );
        for no in [
            "http://git.example.com/a/b/blob/m/x",
            "https://git.example.com:8443/a/b/blob/m/x",
            "https://evil.com/a/b/blob/m/x",
            "https://git.example.com/a/b/tree/m/x",
        ] {
            assert_eq!(apply(&v, no), None, "{no}");
        }
        assert_eq!(
            apply(&v, "https://git.example.com/{repo}/b/blob/x").as_deref(),
            Some("https://raw.example.com/%7Brepo%7D/b/x")
        );
        assert_eq!(v.sites(), ["git.example.com", "raw.example.com"]);
    }

    #[test]
    fn changed_or_unsigned_files_are_refused() {
        let file = String::from_utf8(sign(GOOD, &[1; 32]).unwrap()).unwrap();
        assert_eq!(
            verify(file.replace("raw.example.com", "raw.examp1e.com").as_bytes()).unwrap_err(),
            RulesError::BadSignature
        );
        assert_eq!(verify(GOOD.as_bytes()).unwrap_err(), RulesError::Invalid);
        let key = made(GOOD, 1).publisher_key;
        assert_eq!(made(GOOD, 2).check_update(&key, 1), Err(RulesError::OtherPublisher));
        assert_eq!(made(GOOD, 1).check_update(&key, 2), Err(RulesError::NotNewer));
        assert_eq!(made(GOOD, 1).check_update(&key, 1), Ok(()));
    }

    #[test]
    fn a_link_can_never_choose_the_site() {
        for (from, to) in [
            ("https://a.com/{x}", "https://{x}/f"),
            ("https://{h}/a", "https://b.com/f"),
            ("https://a.com/{x}", "http://b.com/{x}"),
            ("https://a.com/{x}", "https://b.com/{y}"),
            ("https://a.com/{x}/{x}", "https://b.com/{x}"),
        ] {
            let p = serde_json::json!({"id":"x","version":1,"name":"x","rules":[{"match":from,"to":to}]}).to_string();
            assert!(matches!(sign(&p, &[1; 32]), Err(RulesError::BadRule(_))), "{from} {to}");
        }
    }
}
