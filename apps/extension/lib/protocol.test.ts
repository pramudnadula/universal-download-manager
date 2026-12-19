import { expect, test } from "vitest";
import { candidate, describe, mayTakeOver, mediaLinks, parseReply } from "./protocol";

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
