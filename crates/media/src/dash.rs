use crate::{Container, MAX_SEGMENTS, Plan, Refusal, Segment, Track, join, protection_of, unrecognised};
use quick_xml::{Reader, events::Event};
use std::collections::HashMap;
use udm_core::policy::{Protection, Reason};
use url::Url;

/// A plain copy of the XML tree. Names lose their namespace prefix.
#[derive(Debug, Default)]
struct Node {
    name: String,
    attrs: HashMap<String, String>,
    text: String,
    children: Vec<Node>,
}
impl Node {
    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> {
        self.children.iter().filter(move |c| c.name == name)
    }
    fn first(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }
    fn attr(&self, k: &str) -> Option<&str> {
        self.attrs.get(k).map(String::as_str)
    }
    fn number(&self, k: &str) -> Result<Option<u64>, Refusal> {
        self.attr(k).map(|v| v.trim().parse().map_err(|_| unrecognised())).transpose()
    }
    fn find_protection(&self) -> Option<Protection> {
        if self.name == "ContentProtection" || self.name == "pssh" {
            let here = self.attrs.values().map(|v| protection_of(v)).find(|p| *p != Protection::Unknown);
            return Some(here.unwrap_or(Protection::Unknown));
        }
        // Prefer a named system over the general marker beside it.
        let found: Vec<_> = self.children.iter().filter_map(Node::find_protection).collect();
        found.iter().find(|p| **p != Protection::Unknown).or(found.first()).copied()
    }
}

fn parse(text: &[u8]) -> Option<Node> {
    let mut r = Reader::from_reader(text);
    let mut stack = vec![Node::default()];
    let mut buf = Vec::new();
    loop {
        let open = |e: &quick_xml::events::BytesStart| -> Option<Node> {
            let mut n = Node { name: String::from_utf8(e.local_name().as_ref().to_vec()).ok()?, ..Default::default() };
            for a in e.attributes() {
                let a = a.ok()?;
                let value = quick_xml::escape::unescape(std::str::from_utf8(&a.value).ok()?).ok()?.into_owned();
                n.attrs.insert(String::from_utf8(a.key.local_name().as_ref().to_vec()).ok()?, value);
            }
            Some(n)
        };
        match r.read_event_into(&mut buf).ok()? {
            Event::Start(e) => {
                if stack.len() > 40 {
                    return None;
                }
                stack.push(open(&e)?);
            }
            Event::Empty(e) => {
                let n = open(&e)?;
                stack.last_mut()?.children.push(n);
            }
            Event::End(_) => {
                let n = stack.pop()?;
                stack.last_mut()?.children.push(n);
            }
            Event::Text(t) => stack.last_mut()?.text.push_str(std::str::from_utf8(&t).ok()?),
            Event::GeneralRef(t) => {
                let name = std::str::from_utf8(&t).ok()?.to_string();
                let c = quick_xml::escape::unescape(&format!("&{name};")).ok()?.into_owned();
                stack.last_mut()?.text.push_str(&c);
            }
            Event::CData(t) => stack.last_mut()?.text.push_str(std::str::from_utf8(&t).ok()?),
            // Custom entities could hide content, so such documents are refused.
            Event::DocType(_) => return None,
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    let mut root = stack.pop()?;
    (stack.is_empty() && root.children.len() == 1).then(|| root.children.remove(0))
}

/// The video heights on offer. The document must pass the same checks as for a
/// download.
pub fn heights(text: &[u8], base: &Url) -> Result<Vec<u64>, Refusal> {
    read(text, base, None)?;
    let mpd = parse(text).ok_or_else(unrecognised)?;
    let sets = mpd.all("Period").flat_map(|p| p.all("AdaptationSet"));
    let all = sets.flat_map(|set| {
        set.all("Representation").filter_map(move |rep| {
            let get = |k: &str| rep.attr(k).or(set.attr(k));
            let mime = get("mimeType").or(get("contentType")).unwrap_or_default();
            mime.starts_with("video").then(|| get("height")?.parse().ok()).flatten()
        })
    });
    Ok(crate::sorted(all))
}

pub fn read(text: &[u8], base: &Url, max_height: Option<u64>) -> Result<Plan, Refusal> {
    let mpd = parse(text).filter(|n| n.name == "MPD").ok_or_else(unrecognised)?;
    if let Some(p) = mpd.find_protection() {
        return Err(Refusal::drm(p));
    }
    if mpd.attr("type").is_some_and(|t| t != "static") {
        return Err(Refusal::new(Reason::LiveStream));
    }
    let periods: Vec<_> = mpd.all("Period").collect();
    let [period] = periods[..] else { return Err(Refusal::new(Reason::UnsupportedFormat)) };
    // Remote periods load other documents, which were not checked.
    if period.attr("href").is_some() {
        return Err(unrecognised());
    }
    let seconds = period.attr("duration").or(mpd.attr("mediaPresentationDuration")).and_then(duration);
    let base = with_base(&with_base(base, &mpd)?, period)?;

    let mut best: HashMap<&str, (u64, u64, &Node, &Node)> = HashMap::new();
    for set in period.all("AdaptationSet") {
        for rep in set.all("Representation") {
            let get = |k: &str| rep.attr(k).or(set.attr(k));
            let mime = get("mimeType").or(get("contentType")).unwrap_or_default();
            let kind = if mime.starts_with("video") {
                "video"
            } else if mime.starts_with("audio") {
                "audio"
            } else {
                continue;
            };
            let height: u64 = get("height").and_then(|h| h.parse().ok()).unwrap_or(0);
            let rank = match max_height {
                // Nothing above the limit wins over something within it.
                Some(max) if height > max => (0, u64::MAX - height),
                _ => (height + 1, rep.number("bandwidth")?.unwrap_or(0)),
            };
            if best.get(kind).is_none_or(|b| rank > (b.0, b.1)) {
                best.insert(kind, (rank.0, rank.1, set, rep));
            }
        }
    }
    let mut track =
        |kind: &str| best.remove(kind).map(|(_, _, set, rep)| read_track(&base, period, set, rep, seconds)).transpose();
    let (video, audio) = (track("video")?, track("audio")?);
    match (video, audio) {
        (Some(main), audio) => Ok(Plan { main, audio }),
        (None, Some(main)) => Ok(Plan { main, audio: None }),
        _ => Err(unrecognised()),
    }
}

fn with_base(base: &Url, n: &Node) -> Result<Url, Refusal> {
    n.first("BaseURL").map_or_else(|| Ok(base.clone()), |b| join(base, &b.text))
}

fn read_track(base: &Url, period: &Node, set: &Node, rep: &Node, seconds: Option<f64>) -> Result<Track, Refusal> {
    let base = with_base(&with_base(base, set)?, rep)?;
    let mime = rep.attr("mimeType").or(set.attr("mimeType")).unwrap_or_default();
    let container = if mime.ends_with("webm") {
        Container::WebM
    } else if mime.ends_with("mp4") {
        Container::Mp4
    } else {
        return Err(Refusal::new(Reason::UnsupportedFormat));
    };
    // The closest element wins; missing values come from its parents.
    let levels = [rep, set, period];
    let merged = |name: &str| -> Option<Node> {
        let found: Vec<_> = levels.iter().filter_map(|l| l.first(name)).collect();
        (!found.is_empty()).then(|| {
            let mut n = Node { name: name.into(), ..Default::default() };
            for f in found.iter().rev() {
                n.attrs.extend(f.attrs.clone());
            }
            n
        })
    };
    let child =
        |name: &str, inner: &'static str| levels.iter().filter_map(|l| l.first(name)).find_map(|t| t.first(inner));

    if let Some(t) = merged("SegmentTemplate") {
        let id = rep.attr("id").unwrap_or_default();
        let bandwidth = rep.attr("bandwidth").unwrap_or_default();
        let fill = |pattern: &str, number: u64, time: u64| template(pattern, id, bandwidth, number, time);
        let media = t.attr("media").ok_or_else(unrecognised)?;
        let start = t.number("startNumber")?.unwrap_or(1);
        let scale = t.number("timescale")?.unwrap_or(1).max(1);
        let mut segments = vec![];
        let mut push = |number, time| -> Result<(), Refusal> {
            if segments.len() >= MAX_SEGMENTS {
                return Err(unrecognised());
            }
            segments.push(Segment { url: join(&base, &fill(media, number, time)?)?, range: None });
            Ok(())
        };
        if let Some(line) = child("SegmentTemplate", "SegmentTimeline") {
            let entries: Vec<_> = line.all("S").collect();
            let end = seconds
                .map(|s| (s * scale as f64) as u64 + t.number("presentationTimeOffset").ok().flatten().unwrap_or(0));
            let (mut time, mut number) = (0u64, start);
            for (i, s) in entries.iter().enumerate() {
                time = s.number("t")?.unwrap_or(time);
                let d = s.number("d")?.filter(|d| *d > 0).ok_or_else(unrecognised)?;
                let repeat = match s.attr("r").map(|r| r.trim().parse::<i64>()) {
                    None => 0,
                    Some(Ok(r)) if r >= 0 => r as u64,
                    // A negative count repeats until the next entry or the end.
                    Some(Ok(_)) => {
                        let until = match entries.get(i + 1) {
                            Some(n) => n.number("t")?,
                            None => end,
                        };
                        until.ok_or_else(unrecognised)?.saturating_sub(time).div_ceil(d).saturating_sub(1)
                    }
                    Some(Err(_)) => return Err(unrecognised()),
                };
                for _ in 0..=repeat {
                    push(number, time)?;
                    number += 1;
                    time = time.checked_add(d).ok_or_else(unrecognised)?;
                }
            }
        } else {
            let d = t.number("duration")?.filter(|d| *d > 0).ok_or_else(unrecognised)?;
            let count = (seconds.ok_or_else(unrecognised)? * scale as f64 / d as f64 - 1e-6).ceil().max(1.0) as u64;
            for i in 0..count {
                push(start + i, i * d)?;
            }
        }
        if segments.is_empty() {
            return Err(unrecognised());
        }
        let init = t
            .attr("initialization")
            .map(|i| Ok(Segment { url: join(&base, &fill(i, 0, 0)?)?, range: None }))
            .transpose()?;
        return Ok(Track { init, segments, container });
    }
    if merged("SegmentList").is_some() {
        let list = levels.iter().find_map(|l| l.first("SegmentList")).ok_or_else(unrecognised)?;
        let part = |n: &Node, url: &str, range: &str| -> Result<Segment, Refusal> {
            let target = n.attr(url).map_or_else(|| Ok(base.clone()), |u| join(&base, u))?;
            Ok(Segment { url: target, range: n.attr(range).map(byte_range).transpose()? })
        };
        let init = child("SegmentList", "Initialization").map(|i| part(i, "sourceURL", "range")).transpose()?;
        let segments = list.all("SegmentURL").map(|s| part(s, "media", "mediaRange")).collect::<Result<Vec<_>, _>>()?;
        if segments.is_empty() || segments.len() > MAX_SEGMENTS {
            return Err(unrecognised());
        }
        return Ok(Track { init, segments, container });
    }
    // One complete file for the whole track.
    if rep.first("BaseURL").is_none() && set.first("BaseURL").is_none() {
        return Err(unrecognised());
    }
    Ok(Track { init: None, segments: vec![Segment { url: base, range: None }], container })
}

fn byte_range(v: &str) -> Result<(u64, u64), Refusal> {
    let (a, b) = v.split_once('-').ok_or_else(unrecognised)?;
    let (a, b): (u64, u64) =
        (a.trim().parse().map_err(|_| unrecognised())?, b.trim().parse().map_err(|_| unrecognised())?);
    b.checked_sub(a).map(|n| (a, n + 1)).ok_or_else(unrecognised)
}

/// Fills in names such as `$Number%05d$`.
fn template(pattern: &str, id: &str, bandwidth: &str, number: u64, time: u64) -> Result<String, Refusal> {
    let mut out = String::new();
    for (i, piece) in pattern.split('$').enumerate() {
        if i % 2 == 0 {
            out.push_str(piece);
            continue;
        }
        let (name, width) = match piece.split_once('%') {
            Some((n, w)) => {
                (n, w.strip_suffix('d').and_then(|w| w.parse().ok()).filter(|w| *w <= 20).ok_or_else(unrecognised)?)
            }
            None => (piece, 0usize),
        };
        match name {
            "" => out.push('$'),
            "RepresentationID" => out.push_str(id),
            "Bandwidth" => out.push_str(bandwidth),
            "Number" => out.push_str(&format!("{number:0width$}")),
            "Time" => out.push_str(&format!("{time:0width$}")),
            _ => return Err(unrecognised()),
        }
    }
    if pattern.split('$').count().is_multiple_of(2) { Err(unrecognised()) } else { Ok(out) }
}

/// `PT1H2M3.5S` in seconds. Days are supported; months and years are not.
fn duration(s: &str) -> Option<f64> {
    let (date, time) = s.trim().strip_prefix('P')?.split_once('T').unwrap_or((s.trim().strip_prefix('P')?, ""));
    let mut total = 0.0;
    for (text, units) in [(date, &[('D', 86400.0)][..]), (time, &[('H', 3600.0), ('M', 60.0), ('S', 1.0)][..])] {
        let mut number = String::new();
        for c in text.chars() {
            if c.is_ascii_digit() || c == '.' {
                number.push(c);
            } else {
                total += number.parse::<f64>().ok()? * units.iter().find(|u| u.0 == c)?.1;
                number.clear();
            }
        }
        if !number.is_empty() {
            return None;
        }
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn go(inner: &str, attrs: &str) -> Result<Plan, Refusal> {
        let x = format!(
            "<?xml version=\"1.0\"?><MPD xmlns=\"urn:mpeg:dash:schema:mpd:2011\" xmlns:cenc=\"urn:mpeg:cenc:2013\" mediaPresentationDuration=\"PT10S\" {attrs}><Period>{inner}</Period></MPD>"
        );
        read(x.as_bytes(), &Url::parse("https://a.b/v/x.mpd").unwrap(), Some(720))
    }
    const SETS: &str = r#"<AdaptationSet mimeType="video/mp4"><SegmentTemplate timescale="10" duration="40" startNumber="1" media="$RepresentationID$/$Number%03d$.m4s?a=1&amp;b=2" initialization="$RepresentationID$/i.mp4"/>
        <Representation id="hi" height="1080" bandwidth="9"/><Representation id="mid" height="720" bandwidth="5"/><Representation id="low" height="360" bandwidth="1"/></AdaptationSet>
        <AdaptationSet mimeType="audio/mp4"><Representation id="a" bandwidth="1"><SegmentTemplate timescale="10" media="a$Time$.m4s" initialization="a.mp4">
        <SegmentTimeline><S t="5" d="40" r="1"/><S d="20"/></SegmentTimeline></SegmentTemplate></Representation></AdaptationSet>"#;

    #[test]
    fn reads_templates_and_timelines() {
        let p = go(SETS, "type=\"static\"").unwrap();
        let urls =
            |t: &Track| t.segments.iter().map(|s| s.url.as_str().replace("https://a.b/v/", "")).collect::<Vec<_>>();
        assert_eq!(urls(&p.main), ["mid/001.m4s?a=1&b=2", "mid/002.m4s?a=1&b=2", "mid/003.m4s?a=1&b=2"]);
        assert_eq!(p.main.init.unwrap().url.path(), "/v/mid/i.mp4");
        assert_eq!(urls(p.audio.as_ref().unwrap()), ["a5.m4s", "a45.m4s", "a85.m4s"]);
    }

    #[test]
    fn refuses_protected_live_and_unclear() {
        let why = |inner: &str, attrs: &str| go(inner, attrs).unwrap_err();
        let wv = SETS.replacen("<Representation", r#"<ContentProtection schemeIdUri="urn:mpeg:dash:mp4protection:2011" value="cenc"/><ContentProtection schemeIdUri="urn:uuid:EDEF8BA9-79D6-4ACE-A3C8-27DCD51D21ED"><cenc:pssh>AAAA</cenc:pssh></ContentProtection><Representation"#, 1);
        assert_eq!((why(&wv, "").reason, why(&wv, "").protection), (Reason::DrmProtected, Some(Protection::Widevine)));
        // Protection on a track that would not be chosen still refuses everything.
        let deep = SETS.replace(
            r#"<Representation id="low" height="360" bandwidth="1"/>"#,
            r#"<Representation id="low"><ContentProtection schemeIdUri="x"/></Representation>"#,
        );
        assert_eq!(why(&deep, "").reason, Reason::DrmProtected);
        assert_eq!(why(SETS, "type=\"dynamic\"").reason, Reason::LiveStream);
        assert_eq!(why(&SETS.replace("$Time$", "$Odd$"), "").reason, Reason::UnrecognisedManifest);
        assert_eq!(why("", "").reason, Reason::UnrecognisedManifest);
        let dtd = b"<!DOCTYPE MPD [<!ENTITY x \"y\">]><MPD><Period/></MPD>";
        assert_eq!(
            read(dtd, &Url::parse("https://a.b/").unwrap(), None).unwrap_err().reason,
            Reason::UnrecognisedManifest
        );
    }

    #[test]
    fn single_files_and_durations() {
        let p = go(r#"<AdaptationSet mimeType="audio/webm"><Representation id="1" bandwidth="1"><BaseURL>s.webm?x=1&amp;y=2</BaseURL></Representation></AdaptationSet>"#, "").unwrap();
        assert_eq!(
            (p.main.segments[0].url.as_str(), p.main.container, p.audio),
            ("https://a.b/v/s.webm?x=1&y=2", Container::WebM, None)
        );
        assert_eq!(
            [duration("PT1H2M3.5S"), duration("P1DT1S"), duration("P1Y"), duration("x")],
            [Some(3723.5), Some(86401.0), None, None]
        );
    }
}
