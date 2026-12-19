import type { Glance } from "./glance";
import type { KnownSite, SiteInfo } from "./protocol";

export interface Fact { name: string; text: string }
/** Each fact stands alone, so that finding a video never looks like being able
 *  to save it. `seen` is missing if the page could not be read. */
export function siteFacts(site: KnownSite, info: SiteInfo | undefined, seen: Glance | undefined): { state: string; facts: Fact[] } {
  const drm = site.drm || !!seen?.encrypted;
  // A feed can play a video although its address names none.
  const found = !!seen && (seen.videos > 0 || seen.framed);
  const maybe = !found && info?.link === "video";
  const video = !seen ? "This page could not be read."
    : seen.videos > 1 ? "Several players found on this page." : seen.videos ? "Found on this page."
      : seen.framed ? `A ${site.name} player is inside this page.`
        : maybe ? "The link is a video, but no player was found. Start it, then look again." : "None found on this page.";
  const facts = [
    { name: "Video", text: video },
    { name: "Details", text: info?.lookupText ?? "The app did not give any." },
    { name: "Download", text: drm ? "Not possible. The video is protected by DRM." : "Not available in this app." },
    { name: "Official way", text: info ? info.officialWay ?? "None found." : "Unknown without the app." },
  ];
  const state = drm ? "Protected by DRM" : found || maybe || !seen ? `${site.name}: download not allowed` : `${site.name}: no video found here`;
  return { state, facts };
}
