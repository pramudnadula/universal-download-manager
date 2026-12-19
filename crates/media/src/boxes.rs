//! A second check on the media itself, in case a description hides protection.

use crate::{Refusal, protection_of};
use udm_core::policy::{Protection, Reason};

/// Looks for encryption marks in the first part of an MP4 file.
pub fn check_mp4(data: &[u8]) -> Result<(), Refusal> {
    walk(data, 0)
}

fn walk(mut data: &[u8], depth: u8) -> Result<(), Refusal> {
    while data.len() >= 8 {
        let size = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as u64;
        let (size, head) = match size {
            0 => (data.len() as u64, 8),
            1 if data.len() >= 16 => (u64::from_be_bytes(data[8..16].try_into().unwrap_or_default()), 16),
            n => (n, 8),
        };
        if size < head as u64 {
            return Err(Refusal::new(Reason::UnrecognisedManifest));
        }
        let end = usize::try_from(size).unwrap_or(usize::MAX).min(data.len());
        let body = &data[head.min(end)..end];
        match &data[4..8] {
            b"pssh" => return Err(Refusal::drm(system(body))),
            b"encv" | b"enca" | b"enct" | b"encs" | b"sinf" | b"tenc" | b"senc" => {
                return Err(Refusal::drm(Protection::Unknown));
            }
            b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" | b"moof" | b"traf" | b"mvex" if depth < 10 => {
                walk(body, depth + 1)?
            }
            // Version, flags and an entry count come before the entries.
            b"stsd" if depth < 10 && body.len() > 8 => walk(&body[8..], depth + 1)?,
            _ => {}
        }
        data = &data[end..];
    }
    Ok(())
}

/// Looks for scrambled packets in a transport stream.
pub fn check_ts(data: &[u8]) -> Result<(), Refusal> {
    if data.first() != Some(&0x47) {
        // Some streams start with an ID3 tag; anything else is not understood.
        return if data.starts_with(b"ID3") { Ok(()) } else { Err(Refusal::new(Reason::UnrecognisedManifest)) };
    }
    if data.as_chunks::<188>().0.iter().any(|p| p[0] == 0x47 && p[3] & 0xc0 != 0) {
        return Err(Refusal::new(Reason::EncryptedStream));
    }
    Ok(())
}

/// Looks for an encryption entry in the WebM header, before the first media.
pub fn check_webm(data: &[u8]) -> Result<(), Refusal> {
    if !data.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        // Later segments start with media. Their header was already checked.
        return if data.starts_with(&[0x1f, 0x43, 0xb6, 0x75]) {
            Ok(())
        } else {
            Err(Refusal::new(Reason::UnrecognisedManifest))
        };
    }
    let head = data.windows(4).position(|w| w == [0x1f, 0x43, 0xb6, 0x75]).unwrap_or(data.len());
    let has = |id: [u8; 2]| data[..head].windows(2).any(|w| w == id);
    // ContentEncoding together with ContentEncryption.
    if has([0x62, 0x40]) && has([0x50, 0x35]) { Err(Refusal::drm(Protection::Unknown)) } else { Ok(()) }
}

fn system(body: &[u8]) -> Protection {
    let Some(id) = body.get(4..20) else { return Protection::Unknown };
    let h: String = id.iter().map(|b| format!("{b:02x}")).collect();
    protection_of(&format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat()
    }

    #[test]
    fn finds_scrambled_packets() {
        let mut p = vec![0u8; 188 * 3];
        (0..3).for_each(|i| p[i * 188] = 0x47);
        assert!(check_ts(&p).is_ok());
        p[188 * 2 + 3] = 0x80;
        assert_eq!(check_ts(&p).unwrap_err().reason, Reason::EncryptedStream);
        assert!(check_ts(b"<html>").is_err());
    }

    #[test]
    fn finds_encrypted_webm() {
        let head = [0x1a, 0x45, 0xdf, 0xa3, 1, 2, 3];
        assert!(check_webm(&head).is_ok());
        assert!(check_webm(&[&head[..], &[0x62, 0x40, 0x85, 0x50, 0x35, 0x80]].concat()).is_err());
        assert!(check_webm(b"<html>").is_err());
    }

    #[test]
    fn finds_protection_at_any_level() {
        let stsd = |entry: &[u8; 4]| b(b"stsd", &[&[0; 8][..], &b(entry, &[0; 20])].concat());
        let wrap = |inner: Vec<u8>| {
            ["stbl", "minf", "mdia", "trak", "moov"].iter().fold(inner, |x, k| b(k.as_bytes().try_into().unwrap(), &x))
        };
        assert!(check_mp4(&[b(b"ftyp", b"isom"), wrap(stsd(b"avc1"))].concat()).is_ok());
        assert_eq!(check_mp4(&wrap(stsd(b"encv"))).unwrap_err().reason, Reason::DrmProtected);
        let widevine = [0xed, 0xef, 0x8b, 0xa9, 0x79, 0xd6, 0x4a, 0xce, 0xa3, 0xc8, 0x27, 0xdc, 0xd5, 0x1d, 0x21, 0xed];
        let pssh = b(b"moov", &b(b"pssh", &[&[0; 4][..], &widevine].concat()));
        assert_eq!(check_mp4(&pssh).unwrap_err().protection, Some(Protection::Widevine));
        assert!(check_mp4(&[0, 0, 0, 3, b'm', b'o', b'o', b'v']).is_err(), "damaged data is refused");
    }
}
