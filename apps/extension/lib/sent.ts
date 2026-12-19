import { browser } from "wxt/browser";
import { renew } from "./app";
import { keyOf } from "./media";

/** A download that the user sent to the app. Kept in memory only, so that a
 *  newer link to the same media can continue it. */
interface Sent { id: string; url: string }
const MOST = 50;

async function all(): Promise<Sent[]> {
  const { sent } = await browser.storage.session.get("sent");
  return Array.isArray(sent) ? sent as Sent[] : [];
}
let last: Promise<unknown> = Promise.resolve();
/** Changes run one after another, so none is lost. */
function change(f: (list: Sent[]) => Promise<Sent[]>): Promise<void> {
  const next = last.then(async () => browser.storage.session.set({ sent: (await f(await all())).slice(-MOST) }));
  last = next.catch(() => {});
  return next.catch(() => {});
}

export const remember = (id: string, url: string) =>
  change(async (list) => [...list.filter((s) => s.id !== id), { id, url }]);

/** Gives the app a newer link, only for media that the user already sent. */
export async function offerNewer(url: string): Promise<void> {
  const key = keyOf(url), newer = (s: Sent) => s.url !== url && keyOf(s.url) === key;
  if (!(await all()).some(newer)) return;
  await change(async (list) => {
    const kept: Sent[] = [];
    for (const s of list) {
      if (!newer(s)) { kept.push(s); continue; }
      const r = await renew(s.id, url);
      if (r.type !== "renewed") kept.push(s);
      // Otherwise the download is finished or gone, so it needs no more links.
      else if (r.used) kept.push({ id: s.id, url });
    }
    return kept;
  });
}
