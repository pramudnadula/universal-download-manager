import { expect, test } from "vitest";
import type { Download } from "./api";
import { bytes, clock, linksIn, minuteOf, statusLine, timeLeft } from "./format";

const d: Download = {
  id: "1", name: "a", kind: "file", state: "running", site: "", folder: "", path: "", total: 2000, received: 0,
  errorCode: null, errorDetail: null, priority: 0, createdAt: 0, finishedAt: null, scheduleId: null, revision: 0,
};
test("sizes and times", () => {
  expect([0, 999, 1000, 12_345_678, 999_960, 5e12].map(bytes)).toEqual(["0 B", "999 B", "1.0 kB", "12 MB", "1.0 MB", "5.0 TB"]);
  expect([0.2, 90, 5400].map(timeLeft)).toEqual(["1 s left", "2 min left", "1 h 30 min left"]);
  expect(clock(minuteOf("07:05"))).toBe("07:05");
});
test("status lines", () => {
  expect(statusLine(d)).toBe("0 B of 2.0 kB · Connecting");
  expect(statusLine(d, { id: "1", received: 1000, total: 2000, bytesPerSecond: 100 })).toBe("1.0 kB of 2.0 kB · 100 B/s · 10 s left");
  expect(statusLine({ ...d, state: "failed", errorCode: "disk_full" })).toBe("The disk is full.");
  expect(statusLine({ ...d, state: "failed", errorCode: "new_code", errorDetail: "x" })).toBe("x");
});
test("finds links in pasted text", () => {
  expect(linksIn("see https://a.b/c\nhttps://a.b/c http://d.e file:///x")).toEqual(["https://a.b/c", "http://d.e"]);
});
