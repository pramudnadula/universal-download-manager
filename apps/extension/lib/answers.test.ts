import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { Answers, confirmed } from "./answers";
import type { Reply } from "./protocol";

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());
const film = { url: "https://a.b/f.m3u8?Expires=1", kind: "hls" as const };
const one = { id: "v", format: "mp4", exact: false };
const good: Reply = { type: "options", options: { videos: [one], sounds: [], subtitles: [], ffmpegMissing: false } };

test("each video is asked about once, also with a renewed link", async () => {
  const ask = vi.fn(async () => good), a = new Answers(ask, () => {});
  a.want(film); a.want(film);
  await vi.advanceTimersByTimeAsync(1);
  a.want({ ...film, url: "https://a.b/f.m3u8?Expires=2" });
  expect(ask).toHaveBeenCalledTimes(1);
  expect(confirmed(a.get(film))).toBe(true);
});
test("a refusal is final, but a closed app is asked again later", async () => {
  let reply: Reply = { type: "verdict", decision: "refused", message: "No." };
  const ask = vi.fn(async () => reply);
  const a: Answers = new Answers(ask, () => { a.want(film); });
  a.want(film);
  await vi.advanceTimersByTimeAsync(60_000);
  expect(ask).toHaveBeenCalledTimes(1);
  expect(confirmed(a.get(film))).toBe(false);
  reply = { type: "error", code: "app_not_running" };
  const b: Answers = new Answers(ask, () => { b.want(film); });
  b.want(film);
  await vi.advanceTimersByTimeAsync(14_000);
  expect(ask).toHaveBeenCalledTimes(2);
  reply = good;
  await vi.advanceTimersByTimeAsync(2000);
  expect(confirmed(b.get(film))).toBe(true);
  await vi.advanceTimersByTimeAsync(900_000);
  expect(ask).toHaveBeenCalledTimes(3);
});
test("nothing that the app can save means no button", () => {
  expect(confirmed({ type: "options", options: { videos: [], sounds: [], subtitles: [one], ffmpegMissing: true } })).toBe(false);
  expect(confirmed(undefined)).toBe(false);
});
