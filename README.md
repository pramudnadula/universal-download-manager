# Universal Download Manager

A free, open-source download manager for the desktop, with a browser extension.
It is ready to download for Macs. The Windows version is written but has not been
tested on Windows yet. The app is new code, not a fork of another app.

This is an early version. [docs/status.md](docs/status.md) lists what was tested
and what is missing.

## What it does

- Downloads files in several parts at once, and can pause, resume and retry.
- Keeps a queue with priorities, schedules, speed limits and categories.
- Saves unprotected HLS and DASH video streams.
- Finds media on a page and takes links from your browser, after you allow the
  extension in the app.
- Can show a download button on videos, if you turn it on in the extension.
- Lets you choose quality, sound track, only the sound, and subtitles, when a
  stream offers them.
- Saves public videos from YouTube and Facebook, after you turn on
  [website downloads](#website-downloads-optional).
- Explains why a video from Vimeo, TikTok and similar sites cannot be saved, and
  links to the official way where there is one.
- Shows everything you downloaded in a searchable library.
- Can explain failed downloads with an optional assistant. It is off until you
  turn it on, and sends only the kinds of data you allow.

It does not download DRM-protected, encrypted or live streams, so it does not
work with Netflix, Prime Video or Disney+. It also does not save videos that need an
account or a payment. Other large video sites are not supported yet.
[Website support](docs/website-support.md) explains each one. It contains no decryption code.
Download only files that you are allowed to.

## Download

Every file is on the [latest release](https://github.com/pramudnadula/universal-download-manager/releases/latest) page.

| For | File that ends in | State |
| --- | --- | --- |
| Mac with Apple silicon (M1 or newer) | `Mac-Apple-Silicon.zip` | Tested |
| Mac with an Intel processor | `Mac-Intel.zip` | Built, not yet tried on an Intel Mac |
| Browser extension for Chrome, Brave and Edge | `Browser-Extension.zip` | Tested in Brave |
| Windows 10 or 11 (64-bit) | None yet | Written, not tested. You can [build it yourself](#build-it-yourself) |

To see which Mac you have, open the Apple menu and choose **About This Mac**.

## Install

**Mac:** open the zip file and move the app to Applications. Open it once. The app
is not signed with a paid Apple certificate, so the Mac may block it. If it does,
go to **System Settings > Privacy & Security** and choose **Open Anyway**.

**FFmpeg (optional):** streams with separate sound and video need
[FFmpeg](https://ffmpeg.org). On Windows run `winget install ffmpeg`, on a Mac
`brew install ffmpeg`. Everything else works without it.

### Website downloads (optional)

In the app's settings, choose **Turn on website downloads**. The app fetches
[yt-dlp](https://github.com/yt-dlp/yt-dlp) and [Deno](https://github.com/denoland/deno),
about 80 MB, from their official pages and checks both files. Then open a YouTube or
Facebook video, click the extension's icon, choose **Find media on this page**, and
pick a quality. With the [download button](#add-the-browser-extension) turned on, you
can also choose **Download this video** on the player itself. Pasting the video's link
into the app works too. Install FFmpeg to
get the higher qualities.

The terms of YouTube and Facebook may forbid downloading. Save only videos that you
made or may copy. If a website stops working, choose **Update yt-dlp** in the
settings. This feature is new and was tested on one Mac only.

### Add the browser extension

1. Unpack the file that ends in `Browser-Extension.zip` into a folder you will keep.
2. Open `chrome://extensions`, `brave://extensions` or `edge://extensions` and
   turn on **Developer mode**.
3. Choose **Load unpacked** and pick the `chrome-mv3` folder.
4. In the app's settings, choose **Connect** next to your browser.
5. Click the extension's icon, then allow it when the app asks.

**Download button on videos (optional):** click the extension's icon and turn on
**Show a download button on videos**. Your browser asks you to let the extension
read the websites you visit. The extension uses this to notice videos and the
type and size of media files. It keeps these links in the browser's memory until
you close the tab, never on disk, and not for private windows.

On YouTube and Facebook the button appears on every video that the extension can
recognise, and the app learns about a video only when you click it. If website
downloads are off, the button tells you so.

Elsewhere, the button appears only when the app can save the video. To know that, the
extension sends the media links of videos you can see, and the website's name, to
the app on your computer. The app then reads the stream's lists or the file's
details from the server that holds the video. This happens before you click, but
nothing is saved. When you choose a download, the extension also sends the title.
If the page later loads a newer link to the same video, it sends that too, so an
expired download can continue. Turning the option off removes the permission.

## Build it yourself

You need Rust, Node.js 22 and the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

```bash
npm ci --prefix apps/desktop
npm ci --prefix apps/extension
npm --prefix apps/desktop run bundle:debug
npm --prefix apps/extension run build
```

The app is placed in `target/debug/bundle` (on Windows, an installer in its
`nsis` folder), and the extension in
`apps/extension/dist/chrome-mv3`. Load that folder, not `apps/extension`, which
holds only the source.

## Test

```bash
cargo test --workspace
npm --prefix apps/desktop test
npm --prefix apps/extension test
npm --prefix apps/extension run test:browser   # on a Mac, with Chrome and FFmpeg
```

Without FFmpeg, the test for joining sound and video only checks the message.

## Folders

| Folder | Purpose |
| --- | --- |
| `apps/desktop` | Desktop app (Tauri 2, React) |
| `apps/extension` | Browser extension for Chromium browsers and Firefox |
| `crates/core` | Shared types, download policy, safe file names |
| `crates/engine` | HTTP download engine |
| `crates/media` | Readers for clear HLS and DASH, and protection checks |
| `crates/sites` | One module for each known website |
| `crates/store` | SQLite storage |
| `crates/service` | Queue, schedules, categories, library |
| `crates/link` | Connection between the extension and the app |
| `crates/rules` | Signed site rules |
| `crates/assist` | Optional assistant |
| `crates/testserver` | Local server for tests |

## Release a new version

1. Change the version in `Cargo.toml`, `apps/desktop/src-tauri/tauri.conf.json`
   and the `package.json` of `apps/desktop` and `apps/extension`.
2. Run `npm install --package-lock-only` in both app folders and `cargo check`, so
   the lock files get the new version.
3. Add a section for it to [CHANGELOG.md](CHANGELOG.md) and merge to `main`.
4. Push a tag such as `v0.2.0`. GitHub builds the files and publishes the release.

## Licence

[Apache License 2.0](LICENSE). Each release includes the licences of the
libraries it uses. yt-dlp and Deno are not included: the app fetches them from
their own projects, under their own licences, if you turn on website downloads.
