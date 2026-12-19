use crate::{
    Container, Entry, MAX_SEGMENTS, Menu, Pick, Plan, Refusal, Segment, Track, best, join, protection_of, unrecognised,
};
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
    Ok(crate::sorted(menu(text, base)?.videos.iter().map(|v| v.height)))
}

/// Everything the document offers, as far as the app can download it.
pub fn menu(text: &[u8], base: &Url) -> Result<Menu, Refusal> {
    Document::open(text, base)?.menu()
}

pub fn read(text: &[u8], base: &Url, pick: &Pick) -> Result<Plan, Refusal> {
    let doc = Document::open(text, base)?;
    let menu = doc.menu()?;
    let find = |list: &[Entry], id: &Option<String>| list.iter().find(|e| Some(&e.id) == id.as_ref()).cloned();
    let subtitle = find(&menu.subtitles, &pick.subtitle).and_then(|e| e.url).map(|url| Track {
        init: None,
        segments: vec![Segment { url, range: None }],
        container: Container::Audio,
        millis: None,
    });
    let sound = find(&menu.sounds, &pick.sound);
    if let Some(s) = sound.as_ref().filter(|_| pick.sound_only()) {
        return Ok(Plan { main: doc.track(&s.id)?, audio: None, subtitle });
    }
    let Some(video) = best(&menu.videos, pick) else {
        let main = best(&menu.sounds, &Pick::default()).ok_or_else(unrecognised)?;
        return Ok(Plan { main: doc.track(&main.id)?, audio: None, subtitle });
    };
    let sound = sound.map(|s| s.id).or_else(|| video.sound.clone());
    Ok(Plan { main: doc.track(&video.id)?, audio: sound.map(|s| doc.track(&s)).transpose()?, subtitle })
}

/// A document that passed the checks for protection and live streams.
struct Document {
    period: Node,
    base: Url,
    seconds: Option<f64>,
}
impl Document {
    fn open(text: &[u8], base: &Url) -> Result<Self, Refusal> {
        let mut mpd = parse(text).filter(|n| n.name == "MPD").ok_or_else(unrecognised)?;
        if let Some(p) = mpd.find_protection() {
            return Err(Refusal::drm(p));
        }
        if mpd.attr("type").is_some_and(|t| t != "static") {
            return Err(Refusal::new(Reason::LiveStream));
        }
        if mpd.all("Period").count() != 1 {
            return Err(Refusal::new(Reason::UnsupportedFormat));
        }
        let base = with_base(base, &mpd)?;
        let total = mpd.attr("mediaPresentationDuration").map(String::from);
        let at = mpd.children.iter().position(|c| c.name == "Period").ok_or_else(unrecognised)?;
        let period = mpd.children.swap_remove(at);
        // Remote periods load other documents, which were not checked.
        if period.attr("href").is_some() {
            return Err(unrecognised());
        }
        let seconds = period.attr("duration").or(total.as_deref()).and_then(duration);
        Ok(Self { base: with_base(&base, &period)?, period, seconds })
    }

    fn all(&self) -> impl Iterator<Item = (String, &Node, &Node)> {
        self.period.all("AdaptationSet").enumerate().flat_map(|(i, set)| {
            set.all("Representation").enumerate().map(move |(j, rep)| (format!("{i}.{j}"), set, rep))
        })
    }

    fn menu(&self) -> Result<Menu, Refusal> {
        let mut menu = Menu { millis: self.seconds.map(|s| (s * 1000.0) as u64), ..Menu::default() };
        let mut unsupported = None;
        for (at, set, rep) in self.all() {
            let get = |k: &str| rep.attr(k).or(set.attr(k));
            let mime = get("mimeType").or(get("contentType")).unwrap_or_default();
            let number = |k: &str| get(k).and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(0);
            let (height, bandwidth) = (number("height"), rep.number("bandwidth")?.unwrap_or(0));
            let (kind, list) = match mime {
                m if m.starts_with("video") => ('v', &mut menu.videos),
                m if m.starts_with("audio") => ('s', &mut menu.sounds),
                "text/vtt" => ('t', &mut menu.subtitles),
                _ => continue,
            };
            let mut entry = Entry {
                id: format!("{kind}{at}-{height}-{bandwidth}"),
                width: number("width"),
                height,
                fps: get("frameRate").and_then(rate),
                bandwidth,
                codecs: get("codecs").unwrap_or_default().into(),
                language: get("lang").map(String::from),
                name: set.first("Label").map(|l| l.text.trim().to_string()).filter(|l| !l.is_empty()),
                url: None,
                container: None,
                sound: None,
            };
            if kind == 't' {
                // Only subtitles in one file of their own.
                if rep.first("BaseURL").or(set.first("BaseURL")).is_some() {
                    entry.url = Some(with_base(&with_base(&self.base, set)?, rep)?);
                    list.push(entry);
                }
                continue;
            }
            match read_track(&self.base, &self.period, set, rep, self.seconds) {
                Ok(t) => {
                    entry.container = Some(t.container);
                    list.push(entry);
                }
                Err(r) if r.reason == Reason::UnsupportedFormat => unsupported = Some(r),
                Err(r) => return Err(r),
            }
        }
        if menu.videos.is_empty() && menu.sounds.is_empty() {
            return Err(unsupported.unwrap_or_else(unrecognised));
        }
        // The first language is the main one. Sound in the same format as the
        // video is joined most safely.
        let main = menu.sounds.first().and_then(|s| s.language.clone());
        for v in &mut menu.videos {
            let fits = |s: &&Entry| (s.language == main, s.container == v.container, s.bandwidth);
            if let Some(s) = menu.sounds.iter().max_by_key(fits) {
                v.sound = Some(s.id.clone());
                v.bandwidth += s.bandwidth;
            }
        }
        Ok(menu)
    }

    fn track(&self, id: &str) -> Result<Track, Refusal> {
        let at = id.get(1..).and_then(|i| i.split('-').next()).unwrap_or_default();
        let (_, set, rep) = self.all().find(|(a, ..)| a == at).ok_or_else(unrecognised)?;
        read_track(&self.base, &self.period, set, rep, self.seconds)
    }
}

/// `25` or `30000/1001` pictures per second.
fn rate(s: &str) -> Option<f64> {
    let (a, b) = s.split_once('/').unwrap_or((s, "1"));
    let (a, b): (f64, f64) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    (a > 0.0 && b > 0.0).then(|| a / b)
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
    let millis = seconds.map(|s| (s * 1000.0) as u64);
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
        return Ok(Track { init, segments, container, millis });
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
        return Ok(Track { init, segments, container, millis });
    }
    // One complete file for the whole track.
    if rep.first("BaseURL").is_none() && set.first("BaseURL").is_none() {
        return Err(unrecognised());
    }
    Ok(Track { init: None, segments: vec![Segment { url: base, range: None }], container, millis })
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
        read(x.as_bytes(), &Url::parse("https://a.b/v/x.mpd").unwrap(), &Pick::up_to(Some(720)))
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
            read(dtd, &Url::parse("https://a.b/").unwrap(), &Pick::default()).unwrap_err().reason,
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
