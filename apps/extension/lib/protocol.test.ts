import { expect, test } from "vitest";
import { candidate, describe, kindFor, length, mayTakeOver, mediaLinks, nothingFound, optionText, ownerOf, progressText, parseAsk, parseReply, reportLink, siteOf, sorry } from "./protocol";

test("only a matching, complete reply counts as accepted", () => {
  const ok = { v: 1, requestId: "a", type: "accepted", id: "x" };
  expect(parseReply(ok, "a")).toEqual({ type: "accepted", id: "x" });
  for (const bad of [null, "accepted", { ...ok, v: 3 }, { ...ok, requestId: "b" }, { ...ok, id: 1 }, { ...ok, type: "new" }])
    expect(parseReply(bad, "a")).toEqual({ type: "error", code: "bad_reply" });
});
test("candidates carry the site, not the page", () => {
  expect(candidate("https://a.b/x/Master.M3U8?t=1", "https://c.d/private/page?q=1", true)).toEqual({
    url: "https://a.b/x/Master.M3U8?t=1", kind: "hls", pageOrigin: "https://c.d", encryptedMediaSeen: true });
  expect(candidate("https://a.b/x", "about:blank", false)).not.toHaveProperty("pageOrigin");
});
test("finds media links once", () => {
  expect(mediaLinks(["https://a.b/v.mp4?x", "https://a.b/v.mp4?x", "blob:https://a.b/1", "https://a.b/app.js", "", "https://a.b/s.mpd"]))
    .toEqual(["https://a.b/v.mp4?x", "https://a.b/s.mpd"]);
});
test("private windows, small files and local data stay in the browser", () => {
  const d = { url: "https://a.b/f.zip", state: "in_progress", totalBytes: 5e6 };
  expect(mayTakeOver(d)).toBe(true);
  expect(mayTakeOver({ ...d, totalBytes: -1 })).toBe(true);
  for (const no of [{ incognito: true }, { totalBytes: 10 }, { url: "blob:https://a.b/1" }, { state: "complete" }, { byExtensionId: "x" }])
    expect(mayTakeOver({ ...d, ...no })).toBe(false);
});
test("a local address is confirmed in the app", () => {
  expect(describe({ type: "verdict", decision: "needs_confirmation", message: "Local." })).toBe("Local. Add the link in the app to confirm.");
});
test("knows websites whose videos the app may not save", () => {
  expect(siteOf("https://www.youtube.com/watch?v=1")?.name).toBe("YouTube");
  expect(siteOf("https://youtu.be/1")?.name).toBe("YouTube");
  expect(sorry(siteOf("https://www.netflix.com/watch/1")!)).toContain("DRM");
  for (const ok of ["https://notyoutube.com/", "https://youtube.com.a.b/", "chrome://extensions", undefined]) expect(siteOf(ok)).toBeUndefined();
  expect(ownerOf("https://video.twimg.com/a.mp4")?.name).toBe("X");
});
test("explains when nothing was found", () => {
  expect(nothingFound({ streamed: true, frames: true }, false)).toContain("in pieces");
  expect(nothingFound({ streamed: false, frames: true }, false)).toContain("another site");
  expect(nothingFound({ streamed: false, frames: true }, true)).not.toContain("another site");
});
test("a report names only the website, and never a private one", () => {
  const link = new URL(reportLink("https://videos.example.com/private/page?user=me#x")!);
  expect(link.origin + link.pathname).toBe("https://github.com/pramudnadula/universal-download-manager/issues/new");
  expect([...link.searchParams.values()].join()).toBe("Website support: videos.example.com,Please look into supporting videos.example.com.");
  for (const no of ["http://localhost/a", "http://192.168.0.1/", "http://nas/", "http://tv.local/", "http://[::1]/", "file:///a", undefined])
    expect(reportLink(no)).toBeUndefined();
});
test("reads a website's description strictly", () => {
  const site = { name: "YouTube", drm: false, message: "No.", title: "T", author: null, seconds: 5, thumbnail: "data:image/png;base64,AA", official: { label: "Open", url: "https://a.b/" } };
  const read = (site: unknown) => parseReply({ v: 1, requestId: "a", type: "site", site }, "a");
  expect(read(site)).toMatchObject({ type: "site", site: { title: "T", seconds: 5, official: { label: "Open" } } });
  expect(read({ ...site, thumbnail: "https://a.b/x.png", official: { label: "Open", url: "javascript:1" } }))
    .toMatchObject({ site: { thumbnail: undefined, official: undefined } });
  expect(read({ ...site, link: "post", lookupText: "Found.", officialWay: null })).toMatchObject({ site: { link: "post", lookupText: "Found.", officialWay: undefined } });
  expect(read({ ...site, link: "x", lookupText: 1 })).toMatchObject({ site: { link: undefined, lookupText: undefined } });
  for (const bad of [null, {}, { ...site, drm: "no" }, { ...site, message: 1 }]) expect(read(bad)).toEqual({ type: "site", site: undefined });
  expect([length(65), length(3723.4)]).toEqual(["1:05", "1:02:03"]);
});
test("a page can only ask for media that its tab loaded", () => {
  expect(parseAsk({ type: "add", url: "https://a.b/s.m3u8", title: "T", pick: { video: "v1", maxHeight: 720, other: 1 } }))
    .toEqual({ type: "add", url: "https://a.b/s.m3u8", title: "T", pick: { video: "v1", maxHeight: 720 }, again: false });
  expect(parseAsk({ type: "options", url: "https://a.b/s.mpd", extra: 1 })).toEqual({ type: "options", url: "https://a.b/s.mpd" });
  expect(parseAsk({ type: "progress", id: "01a28f72-3cba-7623-8272-d9ae0f24580a" })).toMatchObject({ type: "progress" });
  expect(parseAsk({ type: "progress", id: "../x" })).toBeUndefined();
  expect(parseAsk({ type: "known", start: 5 })).toEqual({ type: "known", start: 5 });
  for (const bad of [null, "add", { type: "add" }, { type: "hello", url: "https://a.b/s.mpd" }, { type: "known", start: "5" },
    { type: "add", url: "file:///a.mp4" }, ...["best", { video: 1 }, { maxHeight: -1 }, { maxHeight: "720" }, { sound: "x".repeat(101) }].map((pick) => ({ type: "add", url: "https://a.b/s.m3u8", pick }))])
    expect(parseAsk(bad)).toBeUndefined();
  expect(kindFor("https://a.b/stream?id=1", { role: "hls" })).toBe("hls");
  expect(kindFor("https://a.b/clip", { role: "file" })).toBe("file");
  expect(kindFor("https://a.b/s.mpd", undefined)).toBe("dash");
  for (const [url, seen] of [["https://a.b/run.exe", undefined], ["https://a.b/seg1.mp4", { role: "piece" }], ["https://a.b/v.mp4", { role: "blocked" }]] as const)
    expect(kindFor(url, seen)).toBeUndefined();
});
test("reads qualities strictly", () => {
  const ok = { v: 1, requestId: "a", type: "qualities", heights: [1080, 720] };
  expect(parseReply(ok, "a")).toEqual({ type: "qualities", heights: [1080, 720] });
  for (const heights of [undefined, "1080", [0], ["720"]]) expect(parseReply({ ...ok, heights }, "a")).toEqual({ type: "error", code: "bad_reply" });
});
test("titles name the file", () => {
  expect(candidate("https://a.b/x.mp4", undefined, false, undefined, "(3)  My\n film ").title).toBe("My film");
  expect(candidate("https://a.b/x.mp4", undefined, false, undefined, "  ")).not.toHaveProperty("title");
});
test("reads options strictly and shows only what is known", () => {
  const video = { id: "v0", height: 1080, fps: 50, format: "mp4", codec: "H.264", size: 45e6, exact: false, language: null, name: null };
  const sound = { id: "s0", height: null, fps: null, format: "m4a", codec: null, size: null, exact: false, language: "fr", name: "French" };
  const read = (options: unknown) => parseReply({ v: 2, requestId: "a", type: "options", options }, "a");
  const r = read({ videos: [video], sounds: [sound], subtitles: [], ffmpegMissing: false, seconds: 5 });
  if (r.type !== "options") throw new Error(r.type);
  expect(optionText(r.options.videos[0]!)).toBe("1080p50 \u00b7 MP4 \u00b7 H.264 \u00b7 about 45 MB");
  expect(optionText(r.options.sounds[0]!, true)).toBe("Sound only \u00b7 French \u00b7 M4A");
  for (const bad of [null, {}, { videos: [video], sounds: [] }, { videos: [{ ...video, id: 1 }], sounds: [], subtitles: [] }])
    expect(read(bad)).toEqual({ type: "error", code: "bad_reply" });
  expect(describe({ type: "duplicate", id: "1", name: "a.mp4", finished: true })).toContain("already saved");
});
test("shows progress without guessing", () => {
  const read = (more: object) => parseReply({ v: 2, requestId: "a", type: "status", id: "1", state: "running", received: 45e5, total: 1e7, ...more }, "a");
  const r = read({});
  if (r.type !== "status") throw new Error(r.type);
  expect(progressText(r.status, 32e5)).toBe("45% \u00b7 3.2 MB/s");
  expect(progressText({ ...r.status, total: undefined })).toBe("4.5 MB");
  expect(progressText({ ...r.status, received: 1e7 })).toBe("99%");
  expect(progressText({ ...r.status, state: "failed", errorCode: "disk_full" })).toBe("The disk is full.");
  expect(read({ received: "5" })).toEqual({ type: "error", code: "bad_reply" });
});
