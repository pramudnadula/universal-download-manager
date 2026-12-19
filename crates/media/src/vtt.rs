//! Joins subtitles that arrive in pieces.

use std::collections::HashSet;

/// One WebVTT file from its pieces. `None` if a piece is something else.
pub fn join(pieces: &[String]) -> Option<String> {
    let mut out = String::from("WEBVTT\n");
    let mut seen = HashSet::new();
    let mut first = None;
    for p in pieces {
        let text = p.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
        if !text.starts_with("WEBVTT") {
            return None;
        }
        let mut blocks = text.split("\n\n").map(|b| b.trim_matches('\n'));
        let start = blocks.next().and_then(offset).unwrap_or(0);
        let shift = start - *first.get_or_insert(start);
        for b in blocks.filter(|b| !b.trim().is_empty()) {
            let block = b.lines().map(|l| moved(l, shift)).collect::<Vec<_>>().join("\n");
            // A text that is shown across two pieces is in both of them.
            if seen.insert(block.clone()) {
                out += "\n";
                out += &block;
                out += "\n";
            }
        }
    }
    Some(out)
}

/// Where a piece starts on the stream's clock, in milliseconds.
fn offset(header: &str) -> Option<i64> {
    let map = header.lines().find_map(|l| l.strip_prefix("X-TIMESTAMP-MAP="))?;
    let get = |name: &str| map.split(',').find_map(|p| p.trim().strip_prefix(name));
    Some(get("MPEGTS:")?.trim().parse::<i64>().ok()? / 90 - time(get("LOCAL:")?.trim())?)
}
fn time(s: &str) -> Option<i64> {
    let (clock, ms) = s.split_once('.')?;
    let seconds = clock.split(':').try_fold(0i64, |t, p| Some(t * 60 + p.parse::<i64>().ok()?))?;
    (ms.len() == 3).then_some(seconds * 1000 + ms.parse::<i64>().ok()?)
}
fn moved(line: &str, shift: i64) -> String {
    let show = |t: i64| {
        let t = t.max(0);
        format!("{:02}:{:02}:{:02}.{:03}", t / 3_600_000, t / 60_000 % 60, t / 1000 % 60, t % 1000)
    };
    let parts = line.split_once("-->").filter(|_| shift != 0).and_then(|(a, b)| {
        let b = b.trim_start();
        let (end, style) = b.split_once(' ').map_or((b, String::new()), |(e, s)| (e, format!(" {s}")));
        Some(format!("{} --> {}{style}", show(time(a.trim())? + shift), show(time(end.trim())? + shift)))
    });
    parts.unwrap_or_else(|| line.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_pieces_once_and_on_one_clock() {
        let piece = |ts: i64, body: &str| {
            format!("\u{feff}WEBVTT\r\nX-TIMESTAMP-MAP=LOCAL:00:00:00.000,MPEGTS:{ts}\r\n\r\n{body}\r\n")
        };
        let all = [
            piece(900_000, "00:01.000 --> 00:02.000\r\nOne\r\n\r\n00:05.000 --> 00:07.000\r\nBoth"),
            piece(900_000, "00:05.000 --> 00:07.000\r\nBoth\r\n\r\n00:08.000 --> 00:09.000 align:start\r\nTwo"),
            piece(1_800_000, "00:00:01.500 --> 00:00:02.000 align:start\r\nThree"),
        ];
        assert_eq!(
            join(&all).unwrap(),
            "WEBVTT\n\n00:01.000 --> 00:02.000\nOne\n\n00:05.000 --> 00:07.000\nBoth\n\n00:08.000 --> 00:09.000 align:start\nTwo\n\n00:00:11.500 --> 00:00:12.000 align:start\nThree\n"
        );
        assert_eq!(join(&["<html>".into()]), None);
    }
}
