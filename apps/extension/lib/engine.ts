import type { Answers } from "./answers";
import { assign, classify, expiry, hlsParts, keyOf, type Item, type Kind, type Offer } from "./media";
import { ownerOf, siteOf } from "./protocol";

/** What one player offers. `sure` is false if the page has several videos and
 *  nothing shows which stream belongs to which. */
export interface View { offers: Offer[]; sure: boolean }
export interface Summary extends View {
  encrypted: boolean; streamed: boolean; frames: boolean; known?: string; seconds?: number; poster?: string;
}
interface Found extends Item { key: string; last: number; reading: boolean; used?: number }
interface Player {
  source: string; since: number; address: string; claimAddress: string;
  encrypted: boolean; claim?: string; previous?: string; view: View;
}
type Root = Document | ShadowRoot;

const NOTHING: View = { offers: [], sure: true };
const SETTLE = 1000;
const EVENTS = ["loadstart", "emptied", "loadedmetadata", "durationchange", "play", "playing", "canplaythrough", "progress", "encrypted"];
const isList = (i: Item) => i.role === "hls" || i.role === "dash";

/** Shadow roots hide players. Extensions may also look into closed ones. */
export function shadowOf(e: Element): ShadowRoot | null {
  if (e.shadowRoot || !e.localName.includes("-")) return e.shadowRoot;
  const api = (globalThis as { chrome?: { dom?: { openOrClosedShadowRoot?: (e: Element) => ShadowRoot | null } } }).chrome?.dom;
  try { return api?.openOrClosedShadowRoot?.(e) ?? (e as { openOrClosedShadowRoot?: ShadowRoot | null }).openOrClosedShadowRoot ?? null; } catch { return null; }
}
/** Where a player gets its media: a link, a script, or nothing we can use. */
export function sourceOf(p: HTMLMediaElement): string {
  // A camera or a call is not a video of the page.
  if (p.srcObject) return p.srcObject instanceof MediaStream ? "" : "script:object";
  return p.currentSrc;
}
/** The video's own title, if the page gives it one. Otherwise the page's title is used. */
export function titleOf(p: HTMLMediaElement): string | undefined {
  const texts = [p.title, p.getAttribute("aria-label"), p.closest("figure")?.querySelector("figcaption")?.textContent];
  return texts.map((t) => t?.replace(/\s+/g, " ").trim()).find((t) => t && t.length > 2 && t.length < 200 && !/^(html5 )?(video|audio|media)?\s*(player)?$/i.test(t));
}
const byScript = (source: string) => source.startsWith("blob:") || source.startsWith("script:");

/** Keeps track of the players and the media of one document. It only reads. */
export class PageMedia {
  readonly players = new Map<HTMLMediaElement, Player>();
  private readonly found = new Map<string, Found>();
  private readonly parts = new Set<string>();
  private readonly roots = new Set<Root>();
  private readonly reads = new Set<Promise<void>>();
  private readonly observer = new MutationObserver(() => this.later(250));
  private performance?: PerformanceObserver;
  private timer?: ReturnType<typeof setTimeout>;
  private due = Infinity;
  private lastNews = 0;
  private stopped = false;
  private known?: string;

  constructor(private readonly changed: () => void = () => {}) {}

  /** Follows the page until `stop`. */
  start() {
    this.performance = new PerformanceObserver((l) => this.entries(l.getEntries()));
    this.performance.observe({ type: "resource", buffered: true });
    this.follow(document);
    this.update();
  }
  stop() {
    this.stopped = true;
    clearTimeout(this.timer);
    this.performance?.disconnect(); this.observer.disconnect();
    for (const r of this.roots) for (const t of EVENTS) r.removeEventListener(t, this.heard, true);
  }
  /** Looks once, for pages that were not followed. */
  async once(): Promise<Summary> {
    this.entries(performance.getEntriesByType("resource"));
    this.update(true);
    await Promise.race([Promise.all(this.reads), new Promise((r) => setTimeout(r, 3000))]);
    this.update(true);
    return this.summary();
  }

  private follow(r: Root) {
    if (this.roots.has(r)) return;
    this.roots.add(r);
    if (!this.performance) return;
    this.observer.observe(r, { childList: true, subtree: true });
    for (const t of EVENTS) r.addEventListener(t, this.heard, true);
  }
  private readonly heard = (e: Event) => {
    if (!(e.target instanceof HTMLMediaElement)) return;
    if (e.type === "encrypted") { this.update(); const p = this.players.get(e.target); if (p) p.encrypted = true; }
    this.later(e.type === "progress" ? 500 : 0);
  };
  private later(ms: number) {
    const at = Date.now() + ms;
    if (this.stopped || at >= this.due) return;
    clearTimeout(this.timer);
    this.due = at;
    this.timer = setTimeout(() => { this.due = Infinity; this.update(); }, ms);
  }

  private entries(list: PerformanceEntry[]) {
    this.add(list.flatMap((e) => {
      const r = e as PerformanceResourceTiming & { contentType?: string };
      const item = classify({
        url: r.name, type: r.contentType, size: r.encodedBodySize, at: Math.round(performance.timeOrigin + r.startTime),
        byPlayer: ["video", "audio", "source"].includes(r.initiatorType),
      });
      return item ? [item] : [];
    }));
  }
  /** Adds media that was loaded. The same media is kept once. */
  add(items: Item[]) {
    for (const i of items) {
      if (i.role === "blocked") this.known ??= i.url;
      const key = keyOf(i.url), old = this.found.get(key);
      if (old) {
        if (i.at >= old.last) { old.last = i.at; old.url = i.url; }
        old.size = i.size ?? old.size;
        // The website's answer knows more than a link does.
        if (i.role === "blocked" || isList(i) || (i.role === "file" && !isList(old))) old.role = i.role;
        if (old.role === "hls") this.read(old);
        continue;
      }
      if (this.found.size >= 500) this.found.delete(this.found.keys().next().value!);
      const f: Found = { ...i, key, last: i.at, reading: false };
      this.found.set(key, f);
      if (isList(f)) this.lastNews = Date.now();
      if (f.role === "hls") this.read(f);
    }
    if (items.length && this.performance) this.later(50);
  }
  private readonly wasRead = new Set<string>();
  /** Reads a playlist that the page itself has just loaded, to tell the main
   *  list from the lists inside it. It stays in this page. */
  private read(f: Found) {
    if (this.wasRead.has(f.key) || this.parts.has(f.key) || this.wasRead.size >= 30) return;
    this.wasRead.add(f.key);
    f.reading = true;
    const work = (async () => {
      try {
        const r = await fetch(f.url, { cache: "force-cache", signal: AbortSignal.timeout(5000) });
        const text = r.ok && Number(r.headers.get("content-length") ?? 0) < 2e6 ? await r.text() : "";
        for (const p of hlsParts(text, r.url) ?? []) this.parts.add(keyOf(p));
      } catch { /* The site may not allow it. Then every list is offered. */ }
      f.reading = false;
      if (this.performance) this.later(0);
    })();
    this.reads.add(work);
    void work.finally(() => this.reads.delete(work));
  }

  private discover() {
    const seen = new Set<HTMLMediaElement>(), queue: Root[] = [document];
    const live = new Set<Root>();
    for (let r = queue.pop(); r; r = queue.pop()) {
      live.add(r);
      this.follow(r);
      for (const e of r.querySelectorAll("*")) {
        if (e instanceof HTMLMediaElement) seen.add(e);
        const s = shadowOf(e);
        if (s) queue.push(s);
      }
    }
    for (const r of this.roots) if (!live.has(r)) {
      this.roots.delete(r);
      for (const t of EVENTS) r.removeEventListener(t, this.heard, true);
    }
    for (const p of this.players.keys()) if (!seen.has(p)) this.players.delete(p);
    return seen;
  }
  /** Links to a stream that the page wrote next to this player. */
  private hints(p: HTMLMediaElement, streams: Found[]): string[] {
    const texts: string[] = [];
    let e: Element | null = p;
    for (let up = 0; e && up < 4; up++, e = e.parentElement) {
      if (e !== p && e.querySelectorAll("video, audio").length > 1) break;
      texts.push(...[...e.attributes].map((a) => a.value));
    }
    return streams.filter((s) => { const path = new URL(s.url).pathname; return path.length > 4 && texts.some((t) => t.includes(path)); }).map((s) => s.key);
  }

  private update(settled = false) {
    if (this.stopped) return;
    const now = Date.now();
    for (const e of this.discover()) {
      const source = sourceOf(e), old = this.players.get(e);
      if (old && old.source === source) { old.encrypted ||= e.mediaKeys !== null; continue; }
      // Another address means another video, so what this player had is old.
      // With the same address it may be an advert, and the video comes back.
      if (old && old.address !== location.href)
        for (const o of old.view.offers) { const f = this.found.get(keyOf(o.url)); if (f && now - f.last > 3000) this.found.delete(f.key); }
      const same = old && old.address === location.href;
      this.players.set(e, {
        source, since: now, address: location.href, claimAddress: old?.claimAddress ?? location.href, encrypted: e.mediaKeys !== null,
        previous: same ? old.claim ?? old.previous : undefined, view: NOTHING,
      });
      if (byScript(source)) this.lastNews = now;
    }
    // The address may change only after the player did.
    for (const p of this.players.values()) if (p.previous && p.claimAddress !== location.href) p.previous = undefined;

    const usable = (f: Found) => !this.parts.has(f.key) && !((expiry(f.url) ?? Infinity) < now);
    const streams = [...this.found.values()].filter((f) => isList(f) && usable(f));
    const all = [...this.players], scripted = all.filter(([, p]) => byScript(p.source));
    const direct = new Set(all.map(([, p]) => (byScript(p.source) ? "" : keyOf(p.source))));
    const quiet = settled || (!streams.some((s) => s.reading) && now - this.lastNews >= SETTLE);
    if (!quiet) this.later(Math.max(100, SETTLE - (now - this.lastNews)));
    else {
      for (const [, p] of scripted) if (p.claim && !this.found.has(p.claim)) p.claim = undefined;
      const open = scripted.filter(([, p]) => !p.claim);
      const taken = new Set(scripted.flatMap(([, p]) => (p.claim ? [p.claim] : [])));
      const free = streams.filter((s) => !taken.has(s.key) && !direct.has(s.key));
      const matches = assign(open.map(([e, p]) => ({ since: p.since, previous: p.previous, hints: this.hints(e, free) })), new Map(free.map((s) => [s.key,
        // A stream that another player had counts as new only if it was loaded again.
        s.used && s.last <= s.used ? 0 : s.last])));
      const locked = open.some(([, p]) => p.encrypted);
      open.forEach(([, p], i) => {
        const m = matches[i]!;
        if (m.sure && m.keys.length === 1) { p.claim = m.keys[0]; p.claimAddress = location.href; this.found.get(p.claim!)!.used = now; return; }
        // One of these streams belongs to a protected player, so none is offered.
        p.view = { offers: locked ? [] : m.keys.flatMap((k) => this.offer(k)), sure: m.keys.length < 2 && open.length < 2 };
      });
    }
    for (const [e, p] of all) {
      if (p.encrypted || !p.source) { p.view = NOTHING; continue; }
      if (!byScript(p.source)) { p.view = { offers: this.files(e, p), sure: true }; continue; }
      if (p.claim) p.view = { offers: this.offer(p.claim), sure: true };
      if (quiet && !p.view.offers.length && scripted.length === 1 && !streams.length) p.view = { offers: this.whole(e, p), sure: true };
    }
    this.changed();
  }
  private offer(key: string): Offer[] {
    const f = this.found.get(key);
    if (!f || !isList(f) || this.parts.has(key) || (expiry(f.url) ?? Infinity) < Date.now()) return [];
    return [{ url: f.url, kind: f.role as Kind }];
  }
  /** A player with its own link, and the other formats it names. */
  private files(e: HTMLMediaElement, p: Player): Offer[] {
    const links = [p.source, ...[...e.querySelectorAll("source")].map((s) => s.src)];
    const offers = new Map<string, Offer>();
    for (const url of links) {
      const f = this.found.get(keyOf(url)), item = classify({ url, at: 0, byPlayer: true });
      const role = f && f.role !== "fetched" ? f.role : item?.role;
      if (role === "blocked") this.known ??= url;
      if (role !== "file" && role !== "hls" && role !== "dash") continue;
      // A file that never ends is a live broadcast.
      if (role === "file" && url === p.source && e.duration === Infinity) continue;
      offers.set(keyOf(url), { url, kind: role, size: f?.size });
    }
    return [...offers.values()];
  }
  /** Some pages load a complete file with a script. That is certain only when
   *  it is the one media file and the player has everything from it. */
  private whole(e: HTMLMediaElement, p: Player): Offer[] {
    const near = [...this.found.values()].filter((f) => (f.role === "fetched" || f.role === "piece") && f.last >= p.since - 30_000);
    const [f] = near, b = e.buffered, d = e.duration;
    if (near.length !== 1 || f!.role !== "fetched" || !f!.size || !Number.isFinite(d) || f!.size < d * 4000) return [];
    return b.length === 1 && b.start(0) < 0.5 && b.end(0) > d - 0.5 ? [{ url: f!.url, kind: "file", size: f!.size }] : [];
  }

  summary(): Summary {
    const all = [...this.players], offers = new Map<string, Offer>();
    for (const [e, p] of all) for (const o of p.view.offers) offers.set(keyOf(o.url), { ...o, title: titleOf(e) });
    const encrypted = all.some(([, p]) => p.encrypted);
    // Sound may play without a visible player.
    if (!offers.size && !encrypted) for (const f of this.found.values()) {
      const gone = this.parts.has(f.key) || (expiry(f.url) ?? Infinity) < Date.now();
      if (!gone && (f.role === "file" || isList(f))) offers.set(f.key, { url: f.url, kind: f.role as Kind, size: f.size });
    }
    const embeds = [...document.querySelectorAll("iframe")].map((f) => f.src).filter(Boolean);
    const blocked = [...this.found.values()].find((f) => f.role === "blocked")?.url ?? this.known;
    return {
      offers: [...offers.values()].slice(0, 20), sure: all.every(([, p]) => p.view.sure), encrypted,
      streamed: all.some(([, p]) => byScript(p.source)), frames: embeds.length > 0,
      known: embeds.find((u) => siteOf(u)) ?? (blocked && ownerOf(blocked) ? blocked : undefined),
      seconds: all.map(([e]) => e.duration).find((d) => Number.isFinite(d) && d > 0),
      poster: all.flatMap(([e]) => (e instanceof HTMLVideoElement && e.poster.startsWith("https://") ? [e.poster] : []))[0],
    };
  }
}
/** The script in a page shares this with the popup. */
export interface Shared { udmMedia?: PageMedia; udmAnswers?: Answers }
export const shared = globalThis as Shared;
