import { keyOf, type Offer } from "./media";
import type { Reply } from "./protocol";

export const confirmed = (r: Reply | undefined) => r?.type === "options" && r.options.videos.length + r.options.sounds.length > 0;
/** Trouble that can pass, such as an app that is not open. */
const passing = (r: Reply) => r.type === "error";
const FIRST_WAIT = 15_000, LONGEST_WAIT = 300_000, AT_ONCE = 3, MOST = 100;

interface Known { reply?: Reply; asking: boolean; next: number; wait: number }
/** Asks the app once about each media link and keeps the answer. */
export class Answers {
  private readonly all = new Map<string, Known>();
  private busy = 0;
  private timer?: ReturnType<typeof setTimeout>;
  constructor(private readonly ask: (o: Offer) => Promise<Reply>, private readonly changed: () => void) {}

  get(o: Offer): Reply | undefined { return this.all.get(`${o.kind} ${keyOf(o.url)}`)?.reply; }
  /** Asks if there is no answer yet, or if it is time for another try. */
  want(o: Offer): void {
    const key = `${o.kind} ${keyOf(o.url)}`, now = Date.now();
    let k = this.all.get(key);
    if (!k) {
      if (this.all.size >= MOST) this.all.delete(this.all.keys().next().value!);
      this.all.set(key, k = { asking: false, next: 0, wait: FIRST_WAIT });
    }
    if (k.asking || (k.reply && !passing(k.reply))) return;
    if (k.next > now) return this.later(k.next - now);
    // The next answer draws again, and then the others get their turn.
    if (this.busy >= AT_ONCE) return;
    const known = k;
    known.asking = true; this.busy++;
    void this.ask(o).then((r) => {
      known.reply = r; known.asking = false; this.busy--;
      known.next = Date.now() + known.wait;
      known.wait = Math.min(known.wait * 2, LONGEST_WAIT);
      this.changed();
    });
  }
  private later(ms: number) {
    this.timer ??= setTimeout(() => { this.timer = undefined; this.changed(); }, ms + 50);
  }
  stop() { clearTimeout(this.timer); }
}
