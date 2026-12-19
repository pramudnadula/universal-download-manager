# Universal Download Manager (working name)

An independent, open-source download manager for the desktop. It is a new
codebase, not a fork. It is an early version: see [docs/status.md](docs/status.md)
for what was tested and what is missing.

| Folder | Purpose |
| --- | --- |
| `apps/desktop` | Desktop app (Tauri 2, React) |
| `apps/extension` | Browser extension for Chromium browsers and Firefox |
| `crates/core` | Shared types, download policy, safe file names |
| `crates/engine` | HTTP download engine |
| `crates/media` | Readers for clear HLS and DASH, and protection checks |
| `crates/store` | SQLite storage |
| `crates/service` | Queue, schedules, categories, library |
| `crates/link` | Connection between the extension and the app |
| `crates/rules` | Signed site rules |
| `crates/assist` | Optional assistant |
| `crates/testserver` | Local server for tests |

The app refuses DRM-protected, encrypted and live streams. It contains no
decryption code.

## Build

You need Rust, Node.js 22 and the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

```bash
npm ci --prefix apps/desktop
npm ci --prefix apps/extension
npm --prefix apps/desktop run bundle:debug
npm --prefix apps/extension run build
```

The app is placed in `target/debug/bundle`. On Windows this is an installer in
the `nsis` folder. It is not signed, so Windows may show a warning. Load the folder
`apps/extension/dist/chrome-mv3` as an unpacked extension (not `apps/extension`
itself, which holds only the source), then use Connect
in the app's settings and allow the extension when the app asks.

Streams with separate sound and video need [FFmpeg](https://ffmpeg.org) on the
computer. On a Mac: `brew install ffmpeg`. On Windows:
`winget install ffmpeg`. Everything else works without it.

## Test

Without FFmpeg, the test for joining sound and video only checks the message.

```bash
cargo test --workspace
npm --prefix apps/desktop test
npm --prefix apps/extension test
```
