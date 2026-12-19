# Changelog

## 0.1.0

The first version, for Windows (64-bit) and Macs with Apple silicon.

- Downloads in several parts, with pause, resume, retries and checksums.
- Queue, priorities, schedules, speed limits, categories and a library.
- Unprotected HLS and DASH streams. Protected streams are refused with a reason.
- Browser extension for Chrome, Brave and Edge.
- Signed site rules and an optional assistant.

Known limits:

- The app is not signed with a developer certificate, so Windows and macOS show
  a warning the first time.
- The Windows version passes its automated tests but has had no hands-on testing.
- There are no automatic updates, sign-in downloads, proxy support or BitTorrent.
