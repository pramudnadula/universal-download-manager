import { expect, test } from "vitest";
import { candidate, describe, length, mayTakeOver, mediaLinks, nothingFound, ownerOf, parseAsk, parseReply, pick, reportLink, siteOf, sorry } from "./protocol";

test("only a matching, complete reply counts as accepted", () => {
  const ok = { v: 1, requestId: "a", type: "accepted", id: "x" };
  expect(parseReply(ok, "a")).toEqual({ type: "accepted", id: "x" });
  for (const bad of [null, "accepted", { ...ok, v: 2 }, { ...ok, requestId: "b" }, { ...ok, id: 1 }, { ...ok, type: "new" }])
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
test("streams come first and hide their own pieces", () => {
  const seen = ["https://a.b/seg1.mp4", "https://a.b/master.m3u8", "https://a.b/seg2.mp4"];
  expect(pick(seen, ["blob:https://a.b/1"])).toEqual(["https://a.b/master.m3u8"]);
  expect(pick(seen, ["https://a.b/trailer.mp4"])).toEqual(["https://a.b/master.m3u8", "https://a.b/trailer.mp4"]);
  expect(pick([], ["https://a.b/v.mp4"])).toEqual(["https://a.b/v.mp4"]);
});
test("knows websites whose videos the app may not save", () => {
  expect(siteOf("https://www.youtube.com/watch?v=1")?.name).toBe("YouTube");
  expect(siteOf("https://youtu.be/1")?.name).toBe("YouTube");
  expect(sorry(siteOf("https://www.netflix.com/watch/1")!)).toContain("DRM");
  for (const ok of ["https://notyoutube.com/", "https://youtube.com.a.b/", "chrome://extensions", undefined]) expect(siteOf(ok)).toBeUndefined();
  expect(ownerOf("https://video.twimg.com/a.mp4")?.name).toBe("X");
  expect(pick(["https://vod.vimeocdn.com/a/master.m3u8", "https://a.b/own.mp4"], [])).toEqual(["https://a.b/own.mp4"]);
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
  for (const bad of [null, {}, { ...site, drm: "no" }, { ...site, message: 1 }]) expect(read(bad)).toEqual({ type: "site", site: undefined });
  expect([length(65), length(3723.4)]).toEqual(["1:05", "1:02:03"]);
});
test("a page can only ask for media links", () => {
  expect(parseAsk({ type: "add", url: "https://a.b/s.m3u8", height: 720 })).toEqual({ type: "add", url: "https://a.b/s.m3u8", height: 720 });
  expect(parseAsk({ type: "inspect", url: "https://a.b/s.mpd", extra: 1 })).toEqual({ type: "inspect", url: "https://a.b/s.mpd" });
  for (const bad of [null, "add", { type: "add" }, { type: "hello", url: "https://a.b/s.mpd" }, { type: "add", url: "https://a.b/run.exe" },
    { type: "add", url: "file:///a.mp4" }, { type: "add", url: "https://a.b/s.m3u8", height: "720" }, { type: "add", url: "https://a.b/s.m3u8", height: -1 }])
    expect(parseAsk(bad)).toBeUndefined();
});
test("reads qualities strictly", () => {
  const ok = { v: 1, requestId: "a", type: "qualities", heights: [1080, 720] };
  expect(parseReply(ok, "a")).toEqual({ type: "qualities", heights: [1080, 720] });
  for (const heights of [undefined, "1080", [0], ["720"]]) expect(parseReply({ ...ok, heights }, "a")).toEqual({ type: "error", code: "bad_reply" });
});
