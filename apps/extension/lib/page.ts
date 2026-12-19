import { browser } from "wxt/browser";
import type { Summary } from "./engine";
import type { Glance } from "./glance";
import { keyOf, type Offer } from "./media";

/** Looks only at the players of a known website. Empty if the page cannot be read. */
export async function look(tabId: number): Promise<Glance | undefined> {
  try {
    const frames = await browser.scripting.executeScript({ target: { tabId, allFrames: true }, files: ["/glance.js"] });
    const all = frames.flatMap((f) => (f.result ? [f.result as unknown as Glance] : []));
    return { videos: all.reduce((n, g) => n + g.videos, 0), encrypted: all.some((g) => g.encrypted), framed: all.some((g) => g.framed) };
  } catch { return undefined; }
}
/** Looks at every frame of a page. Needs a click, or access to the websites. */
export async function scan(tabId: number) {
  const frames = await browser.scripting.executeScript({ target: { tabId, allFrames: true }, files: ["/look.js"] });
  const found = frames.flatMap((f) => (f.result ? [f.result as unknown as Summary] : []));
  const offers = new Map<string, Offer>();
  for (const o of found.flatMap((f) => f.offers)) offers.set(keyOf(o.url), o);
  return {
    offers: [...offers.values()].slice(0, 20), sure: found.every((f) => f.sure),
    known: found.find((f) => f.known)?.known, seconds: found.find((f) => f.seconds)?.seconds, poster: found.find((f) => f.poster)?.poster,
    encrypted: found.some((f) => f.encrypted), streamed: found.some((f) => f.streamed), frames: found.some((f) => f.frames),
  };
}
