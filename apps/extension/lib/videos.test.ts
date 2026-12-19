import { expect, test } from "vitest";
import { videoOf } from "./videos";

test("names one video, without tracking", () => {
  const yt = "https://www.youtube.com/watch?v=aqz-KE-bpKQ", fb = "https://www.facebook.com/watch/?v=123";
  for (const l of ["https://www.youtube.com/watch?v=aqz-KE-bpKQ&list=PL1&t=5s", "https://m.youtube.com/watch?v=aqz-KE-bpKQ", "https://youtu.be/aqz-KE-bpKQ?si=x",
    "https://www.youtube.com/shorts/aqz-KE-bpKQ", "https://www.youtube-nocookie.com/embed/aqz-KE-bpKQ?rel=0"]) expect(videoOf(l), l).toBe(yt);
  for (const l of ["https://www.facebook.com/watch/?v=123&ref=x", "https://www.facebook.com/reel/123/?s=1", "https://www.facebook.com/someone/videos/123/",
    "https://www.facebook.com/someone/videos/a-title/123/", "https://web.facebook.com/video.php?v=123"]) expect(videoOf(l), l).toBe(fb);
  expect(videoOf("https://fb.watch/aB-1/")).toBe("https://fb.watch/aB-1/");
});
test("other pages name none", () => {
  for (const l of [undefined, "", "javascript:1", "https://www.youtube.com/", "https://www.youtube.com/watch", "https://www.youtube.com/watch?v=short", "https://www.youtube.com/embed/videoseries",
    "https://www.youtube.com/@name/videos", "https://www.facebook.com/", "https://www.facebook.com/watch/", "https://www.facebook.com/someone/videos/", "https://youtube.com.evil.test/watch?v=aqz-KE-bpKQ",
    "https://vimeo.com/1", "https://www.netflix.com/watch/1"]) expect(videoOf(l), l).toBeUndefined();
});
