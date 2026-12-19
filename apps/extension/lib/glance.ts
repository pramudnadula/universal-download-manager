import { shadowOf, sourceOf } from "./engine";
import { siteOf } from "./protocol";

/** What can be seen on a page of a website whose videos the app does not save. */
export interface Glance {
  videos: number; encrypted: boolean;
  /** The website's player is in a frame that the extension may not look into. */
  framed: boolean;
}
/** A player's frame, but not one for consent or adverts. */
export const isPlayerFrame = (src: string) => !!siteOf(src) && /\/(player|embed|video)([/.]|$)/.test(new URL(src).pathname);

/** Only looks at the players. It reads no media links and loads nothing. */
export function glance(): Glance {
  const queue: (Document | ShadowRoot)[] = [document];
  let videos = 0, encrypted = false, framed = false;
  for (let r = queue.pop(); r; r = queue.pop()) for (const e of r.querySelectorAll("*")) {
    const s = shadowOf(e);
    if (s) queue.push(s);
    if (!(e instanceof HTMLVideoElement || e instanceof HTMLIFrameElement)) continue;
    const { width, height } = e.getBoundingClientRect();
    const shown = width >= 160 && height >= 90 && (e.checkVisibility?.({ visibilityProperty: true }) ?? true);
    if (shown && e instanceof HTMLIFrameElement) framed ||= isPlayerFrame(e.src);
    if (!shown || !(e instanceof HTMLVideoElement) || !(sourceOf(e) || e.mediaKeys)) continue;
    videos++;
    encrypted ||= e.mediaKeys !== null;
  }
  return { videos, encrypted, framed };
}
