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
- The download button on videos, the list of qualities and the messages for
  YouTube and DRM pages, with the real extension in hidden Chrome and a local
  test site. This includes a player from another site inside a page.
- From the button in a page to a finished file, in one run: hidden Chrome, the real
  extension, the connection program and the app's own code without its window.
  HLS, DASH joined by FFmpeg, sound only and a single file were saved, also from a
  fullscreen player and from the extension's window. FFmpeg confirmed resolution,
  length and sound. The app refuses local addresses, so a special test build treats
  names under `.test` as the local test site. Builds for people do not contain this.
- No button for encrypted streams, live streams and everything else that the app
  cannot save. The panel, its progress, small players, dialogs, and places with a
  control of the player (same test).
- Modules for nine video websites and three DRM services: links, reasons and the
  rule that their videos are refused (automated tests). Titles and pictures from
  the real YouTube, Vimeo and Dailymotion services.
- The panel in the extension, in hidden Chrome: YouTube and an embedded Vimeo
  player with their real titles, DRM, media found, not supported, and the report
  form, which was opened but never sent. The pages themselves were local copies.
- The separate facts for known websites, with the real extension on real pages of
  YouTube, Dailymotion, Facebook, Instagram, TikTok, Twitch and Netflix in hidden
  Chrome. See [website support](website-support.md#compatibility) for each result.
- The refusal with title, picture and official page in the app's window, with
  stand-in answers from the app.
- Finding media, in hidden Chrome with the real extension and a local test site
  that uses hls.js and dash.js. It covers files, HLS and DASH with and without an
  ending in their links, redirects, several players, late and replaced players,
  page changes without a reload, adverts, shadow roots, frames, workers,
  fullscreen, DRM, pieces, and expired and renewed links. Each case must give
  exactly the right media, once, and nothing else in between. Run it with
  `npm --prefix apps/extension run test:browser`. It needs Chrome, FFmpeg, OpenSSL
  and Rust on a Mac.
- The options of a stream: HLS with separate and joined sound, in MP4 and TS
  pieces, and DASH in MP4 and WebM. Every listed quality, sound track and
  sound-only option was downloaded from a local test server, and FFmpeg confirmed
  its resolution, length, codec and sound. Subtitles are saved as a `.vtt` file
  (automated tests with generated H.264, VP8, AAC and Opus samples).
- Names from titles, the question about duplicates, sending only the website's
  origin, and continuing a failed download with a newer link (automated tests).
- The extension sending the chosen option and title, the second question for a
  duplicate, and passing on a newer link by itself, in hidden Chrome with the
  app's real answers. The fallback for an older app was tested with a stand-in app.
- Choosing quality, sound and subtitles in the app's window, with stand-in answers
  from the app.
- Website downloads with yt-dlp and Deno: fetching and checking both programs, the
  list of qualities, and real downloads from YouTube and Facebook, also from the
  real page through the extension in hidden Chrome. See
  [which qualities](website-support.md#compatibility). Pausing and continuing was
  tested on YouTube. Cancelling, refusals and most failures were tested with a
  script in place of yt-dlp. Run the real
  test with `cargo test -p udm-service --test tool -- --ignored`.
- The download button on the real YouTube and Facebook video pages, with its list of
  real qualities, in hidden Chrome without an account. Saving from it, YouTube players
  inside other websites, and lists of Facebook posts were tested on local copies.
- Turning website downloads on in the app's window, with stand-in answers.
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
- Edge and Firefox with the real extension. The Firefox version was only built.
- The browser's own question when the download button is turned on, and the
  button on real video sites. Players that hide their links are not found.
- The button together with the app's window, in a browser that people use.
- The extension on Reddit, and on Vimeo and X beyond what the table says.
- The button in Facebook's real feed, which needs an account.
- Website downloads on Windows, Linux and Intel Macs, and YouTube in 1080p or 2160p.
- Options of other real websites, and formats other than those above.
- The light appearance, and installing site rules through the app's window.
- Downloads from the internet, long lists, speed and memory use.

## Not built

- Downloads that need the browser's sign-in, system proxy support, BitTorrent
  and plugins with their own code. Site rules are data only.
- Signed installers and automatic updates.
- Assistant features other than explaining a failure and suggesting a name.
