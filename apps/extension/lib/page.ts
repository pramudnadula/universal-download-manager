import { browser } from "wxt/browser";
import { mediaLinks } from "./protocol";

/** Runs inside the page the user acted on. Reads addresses only, changes nothing. */
function look() {
  const players = [...document.querySelectorAll<HTMLMediaElement>("video, audio")];
  return {
    urls: [
      ...players.flatMap((p) => [p.currentSrc, ...[...p.querySelectorAll("source")].map((s) => s.src)]),
      ...performance.getEntriesByType("resource").map((e) => e.name),
    ],
    // Set when a player uses DRM, or when the browser met encrypted media.
    encrypted: players.some((p) => p.mediaKeys !== null),
  };
}

export async function scan(tabId: number): Promise<{ links: string[]; encrypted: boolean }> {
  const frames = await browser.scripting.executeScript({ target: { tabId, allFrames: true }, func: look });
  const found = frames.flatMap((f) => (f.result ? [f.result] : []));
  return { links: mediaLinks(found.flatMap((f) => f.urls)), encrypted: found.some((f) => f.encrypted) };
}
