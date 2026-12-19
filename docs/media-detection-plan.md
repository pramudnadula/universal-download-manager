# Plan: media detection and the download panel

Written on 19 December 2026 and approved the same day. **Phases 1 to 3 and
the first part of phase 4 are done.** The rest has not started. The gaps below describe the code before phase 1.

## Goal

A button appears beside a video when the app can really download it. The button
opens a table of the formats and qualities that were found. One click starts the
download in the app, with the right name.

## What this cannot change

The brief says not to bypass YouTube's restrictions, and to show only options that
are authorised. We found no authorised way for this app to save public YouTube
videos ([sources](website-support.md)). So on YouTube the result can become clearer
and more detailed, but a quality table would have to be invented. The same is true
today for the other eight websites in that list. Their owners' own files are the
realistic route, starting with Vimeo.

**Changed later the same day:** the project's owner approved yt-dlp as an option that
users turn on, for public videos without DRM. The qualities on YouTube and Facebook
are real and come from yt-dlp. See
[website support](website-support.md#website-downloads-with-yt-dlp).

## Gaps in the current design

Found by reading the code. Those marked * were not reproduced in a browser.

| # | Gap | Where | Effect |
| --- | --- | --- | --- |
| 1 | Media is recognised only by the ending of its link | `protocol.ts` `MEDIA`, `kind_of` in the app | Streams and files without an ending are missed |
| 2 | The page's own list of loaded files is the only source | `watch.ts`, `page.ts` | Requests made by web workers may be missed*, and the type of a file is unknown |
| 3 | Links belong to a page, not to a player | `watch.ts` `draw` | Only the largest video gets a button, with every link on the page |
| 4 | Nothing watches for players being added or removed | `watch.ts` | The button can stay after a player is removed*. Players inside web components are missed* |
| 5 | The button is an ordinary page element | `watch.ts` | It is hidden behind a fullscreen video* |
| 6 | The app answers only with video heights | `Qualities { heights }` | No format, codec, size, audio-only or subtitle choice |
| 7 | The extension sends no title | `candidate()` | Streams are saved under names such as `video.mp4` |
| 8 | The app never tells the server which website a video was on | `referer(false)` | Servers that expect this may refuse allowed media* |
| 9 | Duplicates are found only for a repeated message | `by_request_key` | The same video can be added twice |
| 10 | Links that expire need a new link by hand | `replace_link` | Long or paused downloads can fail |
| 11 | Browser tests are not part of the repository | | Nothing stops the extension from breaking later. Edge and Firefox were never tested |

**Why only chosen links and browser downloads work today:** this was the first
design. The extension was kept small, asked for no website access, and the app
decided everything from a single link. The optional video button was added on top
of it, without a real detection system underneath.

## What we keep

The download engine, queue, library, policy and DRM refusals, address checks, the
HLS and DASH readers, FFmpeg joining, the approved browser connection, and the
website modules. No existing feature is removed. The database keeps its structure:
extra details go into the existing settings table, so no migration is needed.

## New design

```
page script            background                     app
players, DRM signs --> media register (per tab) ----> probe: formats, sizes
                       network watcher                policy + website module
button and table  <--- one media item per player <--- download options
```

- **Network watcher** (`webRequest`, reading only): sees each media response's type
  and size, including streams without an ending. It stores nothing on disk, skips
  private windows, and runs only while the button is switched on.
- **Media register:** sorts each resource into complete file, stream list, piece or
  temporary link. It joins resources of one video, ties them to a player, removes
  duplicates, and clears them when the page changes.
- **Website adapters:** the extension's part finds the player and video page. The
  app's module keeps the rules and details. Other websites use a general adapter.
- **Contract version 2:** the extension sends title, page, website, type, resource
  and the chosen format. The app answers with a list of options. Version 1 stays, so
  an older extension still works. Cookies and passwords are never sent.

### Browser support

| Need | Chrome | Edge | Firefox |
| --- | --- | --- | --- |
| Watching network responses, reading only | Yes | Yes | Yes |
| Optional website access | 102 | 102 | 128 |
| Page scripts added while running | 96 | 96 | 102 |
| Showing above a fullscreen video (popover) | 114 | 114 | 125 |

Sources: [Chrome webRequest][wr], [Firefox webRequest][ffwr], [Edge API list][edge]
and MDN's compatibility data. Our minimum versions, Chrome 120 and Firefox 128,
cover all of them. The watcher needs access to both the page and the media server,
so it depends on the website permission that the button already asks for.

### Libraries

| Library | Licence | Use |
| --- | --- | --- |
| `m3u8-rs`, `quick-xml` | MIT | Already used. Keep. |
| FFmpeg | Separate program | Already used. Also for audio-only files. |
| `hls.js` | Apache-2.0 | Only in tests, as a real player |
| `dash.js` | BSD-3-Clause | Only in tests, as a real player |
| `m3u8-parser`, `mpd-parser`, Shaka Player | Apache-2.0 | Not needed. The app already reads streams, and one reader is safer than two. |
| Mediabunny | MPL-2.0 | Not needed |

Licences come from the npm and crates.io registries. Nothing is copied from another
download manager.

## Phases

Each phase ends with tests, a build to try, and local commits.

### Phase 1: test site and detection engine

- Put the browser tests in the repository, with a local test site: direct files,
  HLS and DASH with real players, several videos, late loading, player replacement,
  page changes without reload, fullscreen, DRM signs and expired links.
- Build the network watcher, media register and general adapter.
- **Done when** every case on the test site is found once, with the correct type,
  and pieces are never offered as files. Fixes gaps 1 to 4 and 11.

**Result:** done, in Chrome. How it decides:

- A file counts as complete if a player loaded it, not a script. A file that a
  script loaded counts only if it is the single media file and the player holds
  the whole video.
- Players that use a script do not say which stream they play. The extension uses
  the page's own hints and the order of events. If several videos start together
  without a hint, it shows every stream and says that it cannot tell.
- To tell a main HLS list from the lists inside it, the page's script reads the
  list that the page has just loaded, from the browser's cache when possible. The
  website may see one more request for it.
- Turning on the button now also asks for the `webRequest` permission.

### Phase 2: real options from the app

- Contract version 2 and a probe that lists resolution, container, codecs, estimated
  size, sound tracks, subtitles and audio-only.
- Names from the video's title, a duplicate warning, and a fresh link from the open
  page when an old one expires.
- Send only the website's origin, as browsers normally do, never the full page
  link or cookies.
- **Done when** each listed option downloads, and FFmpeg confirms its resolution,
  length and sound. Fixes gaps 6 to 10.

**Result:** done. How it works:

- The app reads every list inside a stream before it shows an option. A list that
  is gone is left out. If one list is protected, the whole stream is refused.
- The list and the download use the same code, so they cannot disagree. The choice
  is kept with the download and also used after a restart.
- A size is exact only if the stream names the bytes of every piece. Otherwise it
  is an estimate and marked "about". Nothing is shown for what a stream does not say.
- Options that need FFmpeg are left out when it is missing, and the app says so.
- An older extension gets version 1 answers. With an older app, the extension
  falls back to version 1 and offers heights only.
- A newer link is accepted only from the extension that added the download, only
  for the same media, and only until the download is finished. The extension keeps
  the sent links in memory, so this ends when the browser closes.
- The website's origin is not sent from a secure page to an insecure address.

The test builds six streams and a file with FFmpeg, downloads every option,
quality with each sound track, and compares resolution, length, codec and tone.

### Phase 3: the button and table

- "Download this video" beside each eligible player, clear of its controls, also in
  fullscreen and in small players.
- A panel with website, picture, title and a table: format, quality, size, Download.
  Then the download's progress.
- The button appears only after the app confirmed at least one option.
- **Done when** the nine steps of the brief pass from start to finish: open, play,
  detect, choose, download and check the file. Fixes gap 5.

**Result:** done, in Chrome and on the local test site. How it works:

- The extension asks the app about the links of videos that can be seen, once for
  each video. A refusal is final. If the app is closed, it asks again later, less
  and less often. Titles are sent only with a chosen download.
- Browsers ignore clicks outside the fullscreen element. The button therefore moves
  into the fullscreen player. A video that is fullscreen by itself cannot contain a
  button, so the button hides until fullscreen ends.
- If the player has a control in the corner, the button takes the other corner or
  a place above the player.
- The panel follows only downloads that this extension added.
- For the tests, a build option lets names under `.test` lead to the local test site.
  It is off in every build for people, and all other address checks stay on.

### Phase 4: website adapters

- Exact results for the nine websites, shown as separate facts: video detected,
  details found, download method, not eligible, or DRM.
- Downloads of your own Vimeo videos as the first real adapter. This needs your
  Vimeo account, a paid plan and an app registration, so it has its own approval.
- **Done when** each result is checked on the real website, and Vimeo has completed a
  real download of a video you own.

**Result of the first part:** done. Each website shows separate facts, and the
[table](website-support.md#compatibility) says how each was checked. Vimeo, X and
Dailymotion could be checked only partly, and Reddit not at all. Your own Vimeo
videos have not started.

### Phase 5: Edge, Firefox and final checks

- Run the same tests in Edge and Firefox, a security review of messages, links and
  stream lists, and a compatibility table for each website and browser.
- **Done when** the table contains only tested results.

## Limits that remain

- DRM-protected, live and encrypted streams are refused.
- Videos that need a sign-in fail, because cookies are never sent to the app.
- A video that is fullscreen without the player around it cannot show the button.
- Some players hide or build their media inside the page. Those get no button.

[wr]: https://developer.chrome.com/docs/extensions/reference/api/webRequest
[ffwr]: https://developer.mozilla.org/en-US/docs/Mozilla/Add-ons/WebExtensions/API/webRequest
[edge]: https://learn.microsoft.com/en-us/microsoft-edge/extensions/developer-guide/api-support
