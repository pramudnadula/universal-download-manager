import { browser } from "wxt/browser";
import { pick } from "./protocol";

/** What the download button's script shares with the popup in each page. */
export interface Watched { seen: Map<string, number>; encrypted: boolean }

/** Runs inside the page the user acted on. Reads addresses only, changes nothing. */
function look() {
  const players = [...document.querySelectorAll<HTMLMediaElement>("video, audio")];
  const watched = (globalThis as { udmWatched?: Watched }).udmWatched;
  return {
    playing: players.flatMap((p) => [p.currentSrc, ...[...p.querySelectorAll("source")].map((s) => s.src)]),
    // The script saw everything. Without it, the browser keeps only the first entries.
    seen: watched ? [...watched.seen.keys()] : performance.getEntriesByType("resource").map((e) => e.name),
    // Set when a player uses DRM, or when the browser met encrypted media.
    encrypted: watched?.encrypted === true || players.some((p) => p.mediaKeys !== null),
    streamed: players.some((p) => p.currentSrc.startsWith("blob:") || p.srcObject !== null),
    frames: document.querySelector("iframe") !== null,
  };
}

export async function scan(tabId: number) {
  const frames = await browser.scripting.executeScript({ target: { tabId, allFrames: true }, func: look });
  const found = frames.flatMap((f) => (f.result ? [f.result] : []));
  return {
    links: pick(found.flatMap((f) => f.seen), found.flatMap((f) => f.playing)),
    encrypted: found.some((f) => f.encrypted), streamed: found.some((f) => f.streamed), frames: found.some((f) => f.frames),
  };
}
