# Changelog

## 0.1.0

The first version, for Macs with Apple silicon.

- Downloads in several parts, with pause, resume, retries and checksums.
- Queue, priorities, schedules, speed limits, categories and a library.
- Unprotected HLS and DASH streams. Protected streams are refused with a reason.
- Browser extension for Chrome, Brave and Edge.
- Signed site rules and an optional assistant.

Known limits:

- The app is not signed with a developer certificate, so macOS shows a warning
  the first time.
- There is no Windows installer yet. The Windows code is in the source, but has
  not been tested on Windows.
- There are no automatic updates, sign-in downloads, proxy support or BitTorrent.
