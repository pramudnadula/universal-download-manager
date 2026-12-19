# Changelog

## Not released yet

- New: an optional download button on videos. It is off until you turn it on in
  the extension, because it needs permission to read the websites you visit.
- With the button on, the extension also finds players that come from another
  site, and links it missed before on long pages.
- New: choose a quality, such as 1080p or 720p, in the extension or the app.
- The extension now explains why videos on YouTube, Netflix, Prime Video and
  Disney+, or videos played in pieces, cannot be saved.

## 0.1.1

Separate downloads for each kind of computer. The app works the same as 0.1.0.

| For | File that ends in |
| --- | --- |
| Mac with Apple silicon (M1 or newer) | `Mac-Apple-Silicon.zip` |
| Mac with an Intel processor | `Mac-Intel.zip` |
| Chrome, Brave and Edge | `Browser-Extension.zip` |

- New: an app for Intel Macs. It was built but not yet tried on an Intel Mac.
- There is no Windows installer yet. The Windows code has not been tested on
  Windows.
- The app is not signed with a developer certificate, so macOS shows a warning
  the first time.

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
