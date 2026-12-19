import { expect, test } from "vitest";
import { siteFacts } from "./facts";
import { isPlayerFrame, type Glance } from "./glance";
import { siteOf, type SiteInfo } from "./protocol";

const youtube = siteOf("https://www.youtube.com/")!, netflix = siteOf("https://www.netflix.com/")!;
const info: SiteInfo = { name: "YouTube", drm: false, message: "No.", link: "video", lookupText: "Found, from YouTube.", officialWay: "YouTube Studio." };
const seen: Glance = { videos: 1, encrypted: false, framed: false };
const read = (...a: Parameters<typeof siteFacts>) => { const { state, facts } = siteFacts(...a); return [state, ...facts.map((f) => f.text)]; };

test("finding a video never looks like being able to save it", () => {
  expect(read(youtube, info, seen)).toEqual(["YouTube: download not allowed", "Found on this page.", "Found, from YouTube.", "Not available in this app.", "YouTube Studio."]);
  expect(read(youtube, { ...info, officialWay: undefined }, { ...seen, videos: 3 })).toMatchObject({ 1: "Several players found on this page.", 4: "None found." });
});
test("says what the app can do with the video", () => {
  const says = (save: SiteInfo["save"], g = seen) => { const all = read(youtube, { ...info, save }, g); return [all[0], all[3]]; };
  expect(says("ready")).toEqual(["YouTube: ready to save", "Choose a quality below."]);
  expect(says("off")).toEqual(["YouTube: website downloads are off", "Possible after you turn on website downloads in the app."]);
  expect(says("open_video")).toEqual(["YouTube: open one video", "Open the page of one video first."]);
  expect(says("ready", { ...seen, encrypted: true })).toEqual(["Protected by DRM", "Not possible. The video is protected by DRM."]);
});
test("says when there is no video, or only a link to one", () => {
  expect(read(youtube, { ...info, link: "other" }, { ...seen, videos: 0 }).slice(0, 2)).toEqual(["YouTube: no video found here", "None found on this page."]);
  expect(read(youtube, info, { ...seen, videos: 0 })[1]).toContain("no player was found");
  expect(read(youtube, info, { ...seen, videos: 0, framed: true })[1]).toBe("A YouTube player is inside this page.");
  expect(read(youtube, info, undefined)[1]).toBe("This page could not be read.");
});
test("DRM comes from the service or from the player itself", () => {
  expect(read(netflix, undefined, { ...seen, videos: 0 })[0]).toBe("Protected by DRM");
  expect(read(youtube, info, { ...seen, encrypted: true })).toMatchObject({ 0: "Protected by DRM", 3: "Not possible. The video is protected by DRM." });
});
test("an older app or no app is not a fact about the website", () => {
  expect(read(youtube, undefined, seen).slice(2)).toEqual(["The app did not give any.", "Not available in this app.", "Unknown without the app."]);
});
test("a consent box is not a player", () => {
  for (const yes of ["https://geo.dailymotion.com/player/xtv3w.html?", "https://player.vimeo.com/video/1084537", "https://www.youtube.com/embed/aqz-KE-bpKQ"]) expect(isPlayerFrame(yes)).toBe(true);
  for (const no of ["", "https://consent.dailymotion.com/index.html?id=1", "https://player.vimeo.com/static/proxy.html", "https://a.b/player/x.html"]) expect(isPlayerFrame(no)).toBe(false);
});
