use chrono::{DateTime, Datelike, TimeZone, Timelike};
use udm_store::Schedule;

/// A window that ends before it starts runs past midnight and belongs to the
/// day it started on. Equal times mean the whole day.
pub fn is_open<Tz: TimeZone>(s: &Schedule, now: DateTime<Tz>) -> bool {
    if !s.enabled {
        return false;
    }
    let minute = (now.hour() * 60 + now.minute()) as u16;
    let today = now.weekday().num_days_from_monday();
    let on = |day: u32| s.days_mask & (1 << day) != 0;
    if s.start_minute == s.end_minute {
        on(today)
    } else if s.start_minute < s.end_minute {
        on(today) && (s.start_minute..s.end_minute).contains(&minute)
    } else {
        (on(today) && minute >= s.start_minute) || (on((today + 6) % 7) && minute < s.end_minute)
    }
}

/// The lowest limit that applies now. Zero means unlimited.
pub fn speed_limit<Tz: TimeZone>(all: &[Schedule], now: DateTime<Tz>, general: u64) -> u64 {
    all.iter()
        .filter(|s| is_open(s, now.clone()))
        .filter_map(|s| s.speed_limit_bps)
        .chain((general > 0).then_some(general))
        .min()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    #[test]
    fn windows_and_limits() {
        // 2026-12-18 is a Friday (bit 4).
        let at = |day, h, m| Utc.with_ymd_and_hms(2026, 12, day, h, m, 0).unwrap();
        let mut s = Schedule {
            id: 1,
            name: "n".into(),
            days_mask: 1 << 4,
            start_minute: 23 * 60,
            end_minute: 6 * 60,
            speed_limit_bps: Some(500),
            enabled: true,
        };
        assert!(is_open(&s, at(18, 23, 30)));
        assert!(is_open(&s, at(19, 5, 59)), "Friday night continues on Saturday");
        assert!(!is_open(&s, at(19, 6, 0)));
        assert!(!is_open(&s, at(18, 5, 0)), "Thursday night is not selected");
        assert_eq!(speed_limit(&[s.clone()], at(18, 23, 30), 900), 500);
        assert_eq!(speed_limit(&[s.clone()], at(18, 12, 0), 900), 900);
        assert_eq!(speed_limit(&[s.clone()], at(18, 12, 0), 0), 0);
        s.enabled = false;
        assert!(!is_open(&s, at(18, 23, 30)));
        (s.enabled, s.start_minute, s.end_minute) = (true, 60, 120);
        assert!(is_open(&s, at(18, 1, 59)) && !is_open(&s, at(18, 2, 0)));
    }
}
