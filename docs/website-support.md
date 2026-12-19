# Website support

What each website allows, what the app does today, and what comes next. Checked on
19 December 2026. This is research, not legal advice.

**Rule:** unless the user turns on website downloads, the app uses only download
methods that a site or the video's owner provides. A video that anyone can watch is
not automatically one that anyone may download.

## What we found

None of the large sites checked gives other apps a general way to download any public
video. Several give the **owner** a way to get their own files.

| Website | What its documents say | Authorised way to get the file |
| --- | --- | --- |
| YouTube | The [terms][yt-terms] forbid downloading unless YouTube or written permission allows it. The [API rules][yt-api] forbid apps from saving videos or helping others to. | Your own uploads, through [YouTube Studio or Google Takeout][yt-own]. The API offers no video file, and its "Creative Commons" label does not add one. |
| Dailymotion | The [terms][dm-terms] forbid automated access without written approval, and restrict downloading. | [Download links][dm-dl] for your own content, with a paid plan feature and a private key. |
| Vimeo | The [terms][vm-terms] forbid downloading and automated access, except through its API or where the service allows it. | [File links][vm-dl] for videos in your own account, with an API token. Vimeo's help pages say a paid plan is needed. A Download button on the page also counts, if the owner left it on. |
| Facebook | [Automated access][meta] is allowed only through Meta's APIs or with written permission. | The [API][fb-video] gives a file link for videos the signed-in person or page has permission to read. |
| Instagram | Same Meta rule. | The [API][ig] covers professional accounts. The file link is left out for licensed music and some other cases. |
| TikTok | The [terms][tt-terms] forbid extracting content with automated tools without approval. | None found. The [API][tt-api] gives a title, cover and player link, but no file. |
| X (Twitter) | The [terms][x-terms] forbid scraping and allow access only through its published interfaces. | The [API][x-api] returns MP4 links. Whether its rules let users keep the files was **not confirmed**. X's [help page][x-help] says that Premium members can download some videos in X. We read that page only through a search engine, because it refused our request. |
| Twitch | The [terms][tw-terms] forbid downloading, except where Twitch expressly permits it. | An official [clip download service][tw], for the broadcaster or their editors. |
| Reddit | The [user agreement][rd-terms] forbids collecting data without permission, and the [API terms][rd-api] allow copying only to show posts in an app. | None found. |

The Chrome Web Store names "facilitating download of YouTube videos" as a
[reason to reject an extension][cws].

### Titles and thumbnails

These official services answered a single test request without a key:

| Website | Title | Thumbnail | Length |
| --- | --- | --- | --- |
| YouTube | Yes | Yes | No |
| Vimeo | Yes | Yes | Yes |
| Dailymotion | Yes | Yes | No |
| TikTok | Answered, but gave no title for the test video | No | No |
| X | Author only | No | No |
| Facebook, Instagram | No. Open without an account [since June 2026][fb-open], but they name no title or author and answered the same for a video that does not exist. Not used. | No | No |
| Reddit | Yes, but we could not read its rules for this. Not used. | No | No |
| Twitch | None found without an account | | |

## Website downloads with yt-dlp

Off until the user turns it on in the app's settings. It then saves **public videos
from YouTube and Facebook**. This is not a method that these websites offer: their
terms, in the table above, forbid it or may forbid it. The app says so before it is
turned on, and asks to save only videos that the user may copy.

- **What runs:** [yt-dlp][yt-dlp], a separate open-source program, and
  [Deno][deno], which yt-dlp needs for YouTube. They are not part of this app's code
  or its installer. The app fetches them, about 80 MB, after the user agrees.
- **Checks:** the app compares both files with their SHA-256 checksums. Deno's is
  written into the app. yt-dlp's comes from GitHub together with the newest version,
  so it finds damaged files but would not notice a break-in at yt-dlp's GitHub
  account. yt-dlp's own signature is not checked.
- **What it never gets:** cookies, passwords or anything else from the browser. The
  user's own yt-dlp settings and plugins are ignored.
- **Refused:** videos with DRM, live streams, and videos that need an account, a
  payment or a membership. Netflix, Prime Video and Disney+ stay refused.
- **Link:** only the plain link of one video is passed on, without tracking details.
- **Sizes:** without FFmpeg, only files that already contain sound are offered.
- **When it stops working:** websites change. "Update yt-dlp" in the settings fetches
  the newest version. The app does not do this by itself.
- **Chrome Web Store:** the extension now helps with YouTube videos, which is one of
  the store's reasons to reject an extension. It is installed from a folder today.

## What the app does today

Each website has its own module in `crates/sites/src/platforms`. A module
recognises links, reads details from the website's official service, and says
which way of downloading the website allows. The download policy then decides.

- **Known websites:** unless website downloads are on and cover the website, videos
  from the nine websites above are refused with a reason, also when their player or media is inside another page. Pictures and
  other files from these websites still work.
- **Exception:** a download that the website itself starts in the browser, such as
  Vimeo's own Download button or YouTube Studio, may be taken over by the app.
- **The video button** appears on YouTube and Facebook videos, also on YouTube
  players inside other websites, and lists the qualities after a click. Before the
  click the extension asks the app only whether website downloads are on, and names
  no page. In a list of Facebook posts, a button appears only if the post links to
  exactly one video. On the other websites in this table there is no button.
- **Panel:** for these websites the extension shows four separate facts: whether a
  video is on the page, where its details come from, whether the app can download
  it, and the website's own way to get the file. Title, picture and length appear
  where the website gives them. DRM is also noticed from the player itself.
- **Looking at the page** starts only after a click on "Find media on this page".
  On these websites it counts the players and reads no media links.
- **Privacy:** the extension sends a page's link to the app, and the app asks the
  website's official service, only after a click on "Find media on this page" or
  Download. The video's id is sent without tracking details.
- **Report this website** opens a GitHub form with only the website's name. Names
  from a private network are never included.

To add a website, add a module and list it in `platforms/mod.rs`. A test checks
that `apps/extension/lib/sites.json` matches.

## How the code compares with the brief

| Need | Today |
| --- | --- |
| HLS and DASH qualities, DRM refusal | Done and tested |
| HLS with AES-128 | Refused. The app cannot tell whether the use of a key is authorised, so this should stay. |
| Choice of sound track, subtitles and format | Done and tested |
| Private addresses, DNS rebinding, redirects | Blocked: addresses are checked in the link, after the DNS lookup and on every redirect |
| Fake messages from web pages | Checked: only real clicks count, and the extension must be approved in the app |
| Limits on untrusted lists | Size and segment limits exist |
| Sites that change video without a new page | Handled and tested on a local page |
| Modules for each website | Done and tested |
| Title, thumbnail, length | Done for YouTube, Vimeo and Dailymotion. Others give less or nothing. |
| Reporting a website | Done. The form was opened in a test, never sent. |
| Edge and Firefox | Never tested |

## Plan

**Step 1: modules and honest answers.** Done, as described above, and checked on the
real websites as listed below.

**Step 2: your own videos.** One website at a time. Each needs a developer
registration and the user's sign-in, with the key kept in the system's password
store.

1. Vimeo: videos in your own account.
2. Twitch: clips of your own channel.
3. Facebook and Instagram: your own pages and professional accounts.
4. Dailymotion: only for partners with the paid feature.

**Step 3: streams.** Done: sound track, subtitle and format choice for any ordinary
website that offers unprotected HLS or DASH. Tested on a local website.

Each module gets tests with saved sample answers and a local test site. A website
counts as supported only after a real download of content we own.

## Compatibility

Links have automated tests. The other columns were checked on one public page of
each real website on 19 December 2026, without an account. "Extension" means the real
extension in hidden Chrome (`npm --prefix apps/extension run check:websites`). "By
hand" means that we looked for the same kind of player in an ordinary browser,
without the extension, because the website turns away hidden browsers.

| Website | Video found on the page | Details | Download in this app | The website's own way |
| --- | --- | --- | --- | --- |
| YouTube | Yes, extension | Title, author, picture | **Yes, after the user turns on website downloads** | Own uploads, in YouTube Studio |
| Dailymotion | By hand: a player in a frame. In hidden Chrome the player did not load. | Title, author, length, picture | Not allowed | Partners, own videos |
| Vimeo | By hand | Title, author, length, picture | Not allowed. Own videos are the best first candidate. | Download button, if the owner allows it |
| Facebook | Yes, extension | Only the page's own title | **Yes, after the user turns on website downloads** | Accounts you manage |
| Instagram | Yes, extension | None | Not allowed | Professional accounts you manage |
| TikTok | Yes, extension | Answered without a title | Not allowed | None found |
| X | By hand | Author only | Not confirmed, so refused | X Premium, for some videos |
| Twitch | Yes, extension, on a channel | None for a channel | Not allowed | Channel owner and editors |
| Reddit | **Not checked.** It refused us. | Not used | Not allowed | None found |
| Netflix | Yes, extension, trailers on the title page | None | Protected by DRM | The service's own app |

Downloads were tested with yt-dlp 2026.12.12 on one public video for each website, on
one Mac. FFmpeg confirmed picture size, length and sound of every saved file.

- **YouTube** (a film with an open licence): saved as MP4 in 720p, 480p, 360p, 240p
  and 144p, as WebM in 1440p, and as sound only. The 720p and 1440p downloads were
  also paused and continued. 1080p and 2160p were listed but not downloaded.
- **Facebook** (a video of Facebook's own page): saved in HD and SD.
- One quality of each was also saved from the real page through the extension.
- Not tested: other kinds of Facebook links such as reels, videos with several
  languages, private or age-limited videos, and other computers.

Prime Video and Disney+ have the
same rules as Netflix in the app, but their pages were not checked.

[yt-terms]: https://www.youtube.com/static?template=terms
[yt-api]: https://developers.google.com/youtube/terms/developer-policies
[yt-own]: https://support.google.com/youtube/answer/56100
[dm-terms]: https://legal.dailymotion.com/en/terms-of-use/
[dm-dl]: https://developers.dailymotion.com/docs/generate-download-urls
[vm-terms]: https://vimeo.com/legal/
[vm-dl]: https://help.vimeo.com/hc/en-us/articles/12427806914577
[meta]: https://developers.facebook.com/docs/development/terms-and-policies/automated-data-collection/
[fb-video]: https://developers.facebook.com/docs/graph-api/reference/video/
[ig]: https://developers.facebook.com/documentation/instagram-platform/reference/instagram-media
[tt-terms]: https://www.tiktok.com/legal/page/us/terms-of-service/en
[tt-api]: https://developers.tiktok.com/docs/en/tiktok-api-v2-video-object
[x-terms]: https://x.com/en/tos
[x-api]: https://docs.x.com/x-api/fundamentals/data-dictionary
[x-help]: https://help.x.com/en/using-x/x-videos
[tw-terms]: https://legal.twitch.com/en/legal/terms-of-service/
[fb-open]: https://developers.facebook.com/blog/post/2026/06/15/tokenless-access-to-meta-oembed-apis/
[tw]: https://discuss.dev.twitch.com/t/get-clips-download-twitch-api-endpoint-now-available-in-open-beta/64334
[rd-terms]: https://redditinc.com/policies/user-agreement
[rd-api]: https://redditinc.com/policies/data-api-terms
[cws]: https://developer.chrome.com/docs/webstore/troubleshooting
[yt-dlp]: https://github.com/yt-dlp/yt-dlp
[deno]: https://github.com/denoland/deno
