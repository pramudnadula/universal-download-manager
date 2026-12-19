import { expect, test } from "vitest";
import { assign, classify, expiry, hlsParts, keyOf, type Loaded } from "./media";

const role = (l: Partial<Loaded> & { url: string }) => classify({ at: 1, byPlayer: false, ...l })?.role;

test("recognises streams by type, without an ending", () => {
  expect(role({ url: "https://a.b/play?id=1", type: "application/vnd.apple.mpegurl; charset=utf-8" })).toBe("hls");
  expect(role({ url: "https://a.b/play?id=1", type: "application/dash+xml" })).toBe("dash");
  expect(role({ url: "https://a.b/Master.M3U8?t=1", type: "text/plain" })).toBe("hls");
  expect(role({ url: "https://a.b/go", finalUrl: "https://c.d/x.mpd", type: "application/xml" })).toBe("dash");
});
test("a file counts as complete only if a player loaded it", () => {
  expect(role({ url: "https://a.b/v", type: "video/mp4", byPlayer: true })).toBe("file");
  expect(role({ url: "https://a.b/v.mp4", byPlayer: true })).toBe("file");
  expect(role({ url: "https://a.b/v.mp4", type: "video/mp4" })).toBe("fetched");
});
test("pieces are never files", () => {
  for (const l of [{ url: "https://a.b/1.ts", type: "video/mp2t" }, { url: "https://a.b/1.m4s", type: "video/mp4" },
    { url: "https://a.b/1", type: "video/iso.segment" }, { url: "https://a.b/1", type: "application/octet-stream" }])
    expect(role(l)).toBe("piece");
});
test("ignores everything else", () => {
  for (const l of [{ url: "https://a.b/app.js", type: "text/javascript" }, { url: "https://a.b/v.mp4", type: "text/html" }, { url: "https://a.b/data" },
    { url: "blob:https://a.b/1", type: "video/mp4" }, { url: "data:video/mp4,1", type: "video/mp4" }, { url: "https://a.b/p.mp4", type: "image/jpeg" }])
    expect(role(l)).toBeUndefined();
});
test("media of known websites is blocked, also behind a redirect", () => {
  expect(role({ url: "https://video.twimg.com/v.mp4", byPlayer: true })).toBe("blocked");
  expect(role({ url: "https://a.b/go", finalUrl: "https://vod.vimeocdn.com/x.m3u8" })).toBe("blocked");
});
test("a renewed link is the same media, another video is not", () => {
  expect(keyOf("https://a.b/v.m3u8?Expires=1&Signature=x#t")).toBe(keyOf("https://a.b/v.m3u8?Expires=2&Signature=y"));
  expect(keyOf("https://a.b/v?id=1")).not.toBe(keyOf("https://a.b/v?id=2"));
  expect(keyOf("https://a.b/v?token=1")).not.toBe(keyOf("https://a.b/v?token=2"));
});
test("reads when a link ends", () => {
  expect(expiry("https://a.b/v?Expires=1700000000")).toBe(1.7e12);
  expect(expiry("https://a.b/v?X-Amz-Date=20260101T000000Z&X-Amz-Expires=60")).toBe(Date.parse("2026-01-01T00:01:00Z"));
  for (const u of ["https://a.b/v", "https://a.b/v?exp=5", "https://a.b/v?expires=never"]) expect(expiry(u)).toBeUndefined();
});
test("finds the lists inside a main playlist", () => {
  const text = '#EXTM3U\r\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="a",URI="sound/a.m3u8"\n#EXT-X-STREAM-INF:BANDWIDTH=1\n# note\n720/v.m3u8?x=1\n#EXT-X-STREAM-INF:BANDWIDTH=2\n/1080.m3u8\n';
  expect(hlsParts(text, "https://a.b/s/master.m3u8")).toEqual(["https://a.b/s/sound/a.m3u8", "https://a.b/s/720/v.m3u8?x=1", "https://a.b/1080.m3u8"]);
  expect(hlsParts("#EXTM3U\n#EXTINF:4,\n1.ts\n", "https://a.b/v.m3u8")).toEqual([]);
  expect(hlsParts("<html>", "https://a.b/v.m3u8")).toBeUndefined();
});
test("one player and one stream belong together", () => {
  expect(assign([{ since: 1e4, hints: [] }], new Map([["m", 0]]))).toEqual([{ keys: ["m"], sure: true }]);
  // The next video was loaded early. It is not this player's stream.
  expect(assign([{ since: 1e4, hints: [] }], new Map([["old", 0], ["m", 9900]]))).toEqual([{ keys: ["m"], sure: true }]);
});
test("after an advert the earlier stream comes back", () => {
  expect(assign([{ since: 1e4, previous: "film", hints: [] }], new Map([["next", 0]]))).toEqual([{ keys: ["film"], sure: true }]);
  expect(assign([{ since: 1e4, previous: "film", hints: [] }], new Map([["new", 11e3]]))).toEqual([{ keys: ["new"], sure: true }]);
});
test("says when it cannot tell which stream belongs to a player", () => {
  const two = [{ since: 0, hints: [] }, { since: 0, hints: [] }], free = new Map([["a", 1], ["b", 2]]);
  expect(assign(two, free)).toEqual([{ keys: ["a", "b"], sure: false }, { keys: ["a", "b"], sure: false }]);
  expect(assign([{ since: 0, hints: ["b"] }, { since: 0, hints: [] }], free)).toEqual([{ keys: ["b"], sure: true }, { keys: ["a"], sure: true }]);
});
