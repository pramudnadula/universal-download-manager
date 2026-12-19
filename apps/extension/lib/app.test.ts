import { beforeEach, expect, test, vi } from "vitest";

const store: Record<string, unknown> = {};
const sent: Record<string, unknown>[] = [];
let app: (m: Record<string, unknown>) => Record<string, unknown>;
vi.mock("wxt/browser", () => ({ browser: {
  runtime: { getManifest: () => ({ version: "1" }), sendNativeMessage: async (_: string, m: Record<string, unknown>) => { sent.push(m); return { v: m.v, requestId: m.requestId, ...app(m) }; } },
  storage: { session: { get: async (k: string) => ({ [k]: store[k] }), set: async (o: object) => void Object.assign(store, o) } },
} }));
const { options, propose } = await import("./app");
const { offerNewer, remember } = await import("./sent");
const film = { url: "https://a.b/f.m3u8?Expires=1&Signature=x", kind: "hls" as const, encryptedMediaSeen: false, title: "Film" };
beforeEach(() => { sent.length = 0; delete store.sent; });

test("an older app still works, without the parts it does not know", async () => {
  const old = (m: Record<string, unknown>) => m.v !== 1 || "title" in (m.candidate as object) || "pick" in m ? { v: 1, type: "error", code: "version_mismatch" }
    : m.type === "inspect" ? { type: "qualities", heights: [720, 360] } : { type: "accepted", id: "1" };
  app = old;
  const r = await options(film);
  expect(r.type === "options" && r.options.videos.map((v) => v.height)).toEqual([720, 360]);
  expect(await propose(film, { maxHeight: 360 })).toEqual({ type: "accepted", id: "1" });
  expect(sent.at(-1)).toMatchObject({ v: 1, type: "propose", maxHeight: 360 });
});
test("a newer link goes to the app only for media that was sent before", async () => {
  let used = true;
  app = () => ({ type: "renewed", used });
  await offerNewer("https://a.b/f.m3u8?Expires=2");
  expect(sent).toEqual([]);
  await remember("7", film.url);
  await offerNewer(film.url);
  await offerNewer("https://a.b/other.m3u8?Expires=2");
  expect(sent).toEqual([]);
  await offerNewer("https://a.b/f.m3u8?Expires=2&Signature=y");
  expect(sent).toMatchObject([{ v: 2, type: "renew", id: "7", url: "https://a.b/f.m3u8?Expires=2&Signature=y" }]);
  used = false;
  await offerNewer("https://a.b/f.m3u8?Expires=3");
  expect(store.sent).toEqual([]);
  await offerNewer("https://a.b/f.m3u8?Expires=4");
  expect(sent.length).toBe(2);
});
