import { expect, test } from "vitest";
import { candidate, describe, mayTakeOver, mediaLinks, nothingFound, parseAsk, parseReply, pick, whyNot } from "./protocol";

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
test("says why a site is not supported", () => {
  expect(whyNot("https://www.youtube.com/watch?v=1")).toContain("YouTube");
  expect(whyNot("https://youtu.be/1")).toContain("YouTube");
  expect(whyNot("https://www.netflix.com/watch/1")).toContain("DRM");
  for (const ok of ["https://notyoutube.com/", "https://youtube.com.a.b/", "chrome://extensions", undefined]) expect(whyNot(ok)).toBeUndefined();
  expect(nothingFound({ streamed: true, frames: true }, false)).toContain("in pieces");
  expect(nothingFound({ streamed: false, frames: true }, false)).toContain("another site");
  expect(nothingFound({ streamed: false, frames: true }, true)).not.toContain("another site");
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
