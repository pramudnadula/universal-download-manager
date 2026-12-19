# Changelog

## Not released yet

- New: save public videos from YouTube and Facebook, in the extension or the app,
  with a choice of quality or only the sound. Turn on "Website downloads" in the
  app's settings first. The app then fetches yt-dlp and Deno, two separate programs.
  Videos with DRM, live videos, and videos that need an account or a payment are
  refused.
- New: the download button also appears on YouTube and Facebook videos, and on YouTube
  players inside other websites. The app learns about a video only when you click it.
- Changed: after a short problem, the download button tries again after 2 seconds
  instead of 15.
- New: for websites such as YouTube and Vimeo, the extension shows separate facts:
  whether a video is on the page, where its details come from, whether the app can
  save it, and the website's own way to get the file.
- Fixed: the extension said "download not allowed" on pages without any video.
- Fixed: Netflix links with a country code are recognised.
- New: "Download this video" opens a panel with the picture, title and a table of
  formats, qualities and sizes. It also shows the progress of the download. It
  stays clear of the player's own controls and works in small players, dialogs
  and fullscreen.
- Changed: the download button appears only after the app confirmed that it can
  save the video. The app checks the links of videos you can see for this.
- New: an optional download button on videos. It is off until you turn it on in
  the extension, because it needs permission to read the websites you visit.
- With the button on, the extension also finds players that come from another
  site, and links it missed before on long pages.
- New: choose what to save from a stream, in the extension or the app: quality,
  sound track, only the sound, and subtitles. Format, codec and size are shown when
  the stream states them.
- New: videos get their name from the title on the page.
- New: the app asks before it adds the same video a second time.
- New: when a link expires, the download continues with the newer link that the
  page loads. This works while the browser stays open, for videos you sent to the
  app from the extension.
- Changed: the app tells a server which website a video was on, as browsers do. It
  sends only the website's name, never the page.
- Fixed: WebM videos saved from a stream now say how long they are, if FFmpeg is
  installed.
- Fixed: a name such as ". .film" could make a hidden file.
- New: a panel shows what was found on a page, with title, picture and length
  where possible, and says why a video cannot be saved.
- Changed: the app no longer downloads videos from YouTube, Dailymotion, Vimeo,
  Facebook, Instagram, TikTok, X, Twitch and Reddit by their links, because these
  websites do not allow it or we could not confirm that they do. YouTube and Facebook
  work after you turn on website downloads. Downloads that
  the website itself starts in your browser still work.
- New: the extension finds streams and files whose links have no ending such as
  `.mp4`, and gives each video on a page its own download button.
- New: with the download button on, the extension also reads the type and size of
  media responses. It keeps them in memory only and sends none of them anywhere.
- Fixed: pieces of a video, or a list of one quality, are no longer offered as
  separate downloads.
- New: report an unsupported website through a GitHub form.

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
