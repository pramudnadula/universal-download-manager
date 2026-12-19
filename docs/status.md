# Status

Last checked on 19 December 2026, on one Mac with Apple silicon.

## Works and was tested

- HTTP downloads in parallel parts, pause, resume after a restart, retries,
  new links for expired downloads, speed limits, checksums (automated tests).
- Queue, priorities, schedules, categories and library (automated tests).
- Clear HLS and DASH. DRM-protected, encrypted and live streams are refused
  before any media is requested (automated tests and the real app).
- Links to web pages are reported instead of saved, unless the link ends in
  .html. Netflix, Prime Video and Disney+ links are refused with the DRM reason
  (automated tests, not against the real sites).
- Joining separate sound and video with FFmpeg 9.1: HLS with MP4 or TS pieces,
  and DASH. The joined file decodes to the same picture and sound as the
  pieces (automated tests on short H.264 and AAC samples, not the app's window).
- Adding, pausing, the warning for local addresses, the DRM message, settings
  and library in the packaged debug app.
- The extension in Brave 157 with a temporary profile: connection, approval in
  the app, finding a video on a page, and the app's answer.
  Adding a download from the extension was tested only with automated tests.
- Site rules and the assistant's consent checks (automated tests). The
  assistant ran only against stand-in servers, never a real model.

## Not tested

- Windows. The browser connection (a private named pipe and the registry) and
  the installer settings are written, and all Rust code passes a Windows type
  check, but nothing has run on Windows yet. `.github/workflows/windows.yml`
  runs the tests there and builds the installer.
- The app for Intel Macs. It is built on a Mac with Apple silicon and was never
  opened on an Intel Mac.
- Linux.
- Chrome, Edge and Firefox with the real extension.
- Joining WebM tracks, and other video or sound formats.
- The light appearance, and installing site rules through the app's window.
- Downloads from the internet, long lists, speed and memory use.

## Not built

- Downloads that need the browser's sign-in, system proxy support, BitTorrent
  and plugins with their own code. Site rules are data only.
- Signed installers and automatic updates.
- Assistant features other than explaining a failure and suggesting a name.
