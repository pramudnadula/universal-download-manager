import { browser } from "wxt/browser";
import { Answers, confirmed } from "../lib/answers";
import { PageMedia, shared, titleOf, type View } from "../lib/engine";
import { showDownloads, TABLE_STYLE, type Actions } from "../lib/list";
import type { Item } from "../lib/media";
import { findSpot, position, type Spot } from "../lib/place";
import { cleanTitle, siteOf, type Reply } from "../lib/protocol";
import type { News } from "../lib/register";
import { videoNear, videoOf } from "../lib/videos";

const LABEL = "Download this video";
const STYLE = `
  :host { all: initial; }
  .box { font: 14px/1.4 system-ui, sans-serif; color: #f4f4f5; display: grid; gap: 6px; transition: opacity .2s; }
  .box.right { justify-items: end; } .box.idle { opacity: 0; } .box:focus-within { opacity: 1; }
  .bar, .menu { background: #18181bf2; border: 1px solid #fff3; border-radius: 8px; box-shadow: 0 2px 10px #0006; }
  .bar { display: flex; width: max-content; }
  button { all: unset; box-sizing: border-box; cursor: pointer; padding: 6px 10px; border-radius: 7px; font-weight: 600; white-space: nowrap; }
  button:hover { background: #fff2; } button:focus-visible { outline: 2px solid #5eead4; } button:disabled { opacity: .5; cursor: default; }
  .menu { box-sizing: border-box; padding: 12px; width: min(350px, calc(100vw - 16px)); max-height: min(440px, calc(100vh - 60px)); overflow: auto; display: grid; gap: 10px; }
  [hidden] { display: none !important; }
  .about { display: grid; grid-template-columns: auto 1fr; gap: 10px; align-items: center; min-width: 0; } .about div { min-width: 0; display: grid; }
  .about canvas, .about img { width: 96px; height: 54px; object-fit: cover; border-radius: 4px; background: #000; }
  .about strong { overflow: hidden; display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow-wrap: anywhere; } .about span { opacity: .75; font-size: 12px; overflow: hidden; text-overflow: ellipsis; }
  ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 12px; } p { margin: 0; } p:empty { display: none; }
  select { font: inherit; color: inherit; background: #27272a; border: 1px solid #fff3; border-radius: 6px; padding: 4px; }
  .menu button { background: #0f766e; padding: 4px 10px; justify-self: start; } .menu button:hover { background: #115e59; }
  @media (prefers-reduced-motion: reduce) { .box { transition: none; } }
  ${TABLE_STYLE}
`;

const send = async <T = Reply>(ask: object): Promise<T> => {
  try { return await browser.runtime.sendMessage(ask); } catch { return { type: "error", code: "reload_page" } as T; }
};
const make = <K extends keyof HTMLElementTagNameMap>(tag: K, className = "", text = "") =>
  Object.assign(document.createElement(tag), { className, textContent: text });

/** The picture that the player shows now. It never leaves the page. */
function pictureOf(v: HTMLMediaElement): HTMLElement | undefined {
  if (!(v instanceof HTMLVideoElement)) return undefined;
  if (v.readyState >= 2 && v.videoWidth) {
    const c = make("canvas");
    c.width = 192; c.height = 108;
    const scale = Math.max(c.width / v.videoWidth, c.height / v.videoHeight), w = v.videoWidth * scale, h = v.videoHeight * scale;
    c.getContext("2d")?.drawImage(v, (c.width - w) / 2, (c.height - h) / 2, w, h);
    return c;
  }
  if (!v.poster) return undefined;
  const img = make("img");
  img.alt = ""; img.src = v.poster;
  img.addEventListener("error", () => img.remove());
  return img;
}
/** Where the button can be used. In fullscreen, browsers ignore clicks on
 *  everything outside the fullscreen element. There is no place if that is a
 *  bare video, because a video cannot contain a button. */
function homeOf(player: Element): Node | undefined {
  const root = player.getRootNode() as Document | ShadowRoot, dialog = player.closest("dialog[open]");
  let full: Element | null = document.fullscreenElement;
  if (!full) return dialog ?? document.documentElement;
  // Inside a component, the document names only the component.
  for (let at: Element | null = player; !full.contains(at); at = (at.getRootNode() as ShadowRoot).host ?? null) if (!at) return undefined;
  if (root instanceof ShadowRoot) {
    full = root.fullscreenElement;
    if (!full) return dialog ?? root;
  }
  if (full instanceof HTMLMediaElement) return undefined;
  return dialog && full.contains(dialog) ? dialog : full;
}

/** The button and the panel of one player. */
class Button {
  private readonly host = document.createElement("div");
  private readonly box = make("div", "box");
  private readonly bar = make("div", "bar");
  private readonly menu = make("div", "menu");
  private readonly open = make("button", "", LABEL);
  private readonly about = make("div", "about");
  private readonly list = make("ul");
  private readonly note = make("p");
  private readonly jobs = make("div");
  private view: View = { offers: [], sure: true };
  private shown = "";
  private small = false;
  private running = "";
  private spot?: Spot;
  private checked = 0;
  private resting = false;

  constructor(private readonly player: HTMLMediaElement, private readonly answers: Answers, private readonly act: Actions, private readonly moved: () => void, hide: () => void) {
    const root = this.host.attachShadow({ mode: "closed" }), close = make("button", "", "\u00d7");
    close.setAttribute("aria-label", "Hide the download buttons on this page");
    this.note.setAttribute("role", "status");
    this.menu.setAttribute("role", "group"); this.menu.setAttribute("aria-label", LABEL);
    this.bar.append(this.open, close); this.menu.append(this.about, this.list, this.note, this.jobs); this.box.append(this.bar, this.menu);
    root.append(make("style", "", STYLE), this.box);
    this.expand(false); this.name();
    // Only real clicks count, and the player below must not react to them.
    for (const type of ["click", "dblclick", "mousedown", "mouseup", "pointerdown", "pointerup", "keydown", "keyup", "keypress"]) {
      root.addEventListener(type, (e) => { if (!e.isTrusted) { e.stopImmediatePropagation(); e.preventDefault(); } }, true);
      this.host.addEventListener(type, (e) => e.stopPropagation());
    }
    this.open.addEventListener("click", () => {
      if (this.menu.hidden) this.fill();
      this.expand(!!this.menu.hidden);
      if (!this.menu.hidden) this.list.querySelector("button")?.focus({ preventScroll: true });
    });
    this.box.addEventListener("keydown", (e) => { if (e.key === "Escape" && !this.menu.hidden) { this.expand(false); this.open.focus(); e.preventDefault(); } });
    close.addEventListener("click", hide);
  }
  private name() {
    this.open.textContent = this.running || (this.small ? "\u2193" : LABEL);
    this.open.setAttribute("aria-label", this.running ? `${LABEL}: ${this.running}` : LABEL);
    this.open.title = LABEL;
  }
  private expand(yes: boolean) {
    this.menu.hidden = !yes; this.open.setAttribute("aria-expanded", String(yes));
    // At once, because a click could miss a panel that moves a moment later.
    if (this.host.isConnected) this.place(this.player.getBoundingClientRect());
    this.moved();
  }
  private fill() {
    const own = this.view.offers[0]?.title ?? titleOf(this.player), text = make("div"), title = make("strong", "", cleanTitle(own ?? document.title)), from = make("span", "", location.hostname);
    const picture = pictureOf(this.player);
    text.append(title, from);
    this.about.replaceChildren(...(picture ? [picture] : []), text);
    // In a frame, the page around it knows the title and the website.
    if (window !== top) void send<{ title?: string; site?: string }>({ type: "page" }).then((p) => {
      if (!own && p.title) title.textContent = p.title;
      if (p.site) from.textContent = p.site;
    });
    const site = this.view.offers[0]?.kind === "site" ? siteOf(this.view.offers[0].url)?.name : undefined;
    this.note.textContent = site ? `${site}'s terms may forbid this. Save only videos that you may copy.` : this.view.sure ? "" : "This page has several videos, so check the name.";
    showDownloads({ list: this.list, note: this.note, jobs: this.jobs }, this.view.offers, this.act, {
      names: this.view.offers.length > 1, known: (o) => this.answers.get(o),
      running: (t) => { if (t !== this.running) { this.running = t; this.name(); this.moved(); } },
    });
  }
  offer({ offers, sure }: View, title: string | undefined) {
    const now = JSON.stringify(offers.map((o) => o.url));
    this.view = { sure, offers: offers.map((o) => ({ ...o, title })) };
    if (now === this.shown) return;
    this.shown = now; this.running = ""; this.name();
    this.expand(false);
  }
  /** The last element in the browser's top layer is in front of everything. */
  raise() {
    // A modal dialog makes everything outside it unusable, like fullscreen.
    const parent = homeOf(this.player);
    if (!parent) return this.hide();
    if (this.host.parentNode !== parent) parent.appendChild(this.host);
    try {
      this.host.popover = "manual";
      if (this.host.matches(":popover-open")) this.host.hidePopover();
      this.host.showPopover();
    } catch { /* Without it the button still has the highest order in the page. */ }
  }
  place(r: DOMRect) {
    const small = r.width < 300 || r.height < 170;
    if (small !== this.small) { this.small = small; this.name(); }
    if (!this.host.isConnected) { this.host.style.cssText = "all:initial;position:fixed;visibility:hidden"; this.raise(); }
    const size = { w: this.bar.offsetWidth, h: this.bar.offsetHeight };
    // Controls can appear later, so the place is checked again now and then.
    if (this.menu.hidden && (!this.spot || Date.now() - this.checked > 1500)) { this.spot = findSpot(r, size, this.host); this.checked = Date.now(); }
    const spot = this.spot ?? { side: "right", above: false };
    this.box.classList.toggle("right", spot.side === "right");
    const menu = this.menu.hidden ? undefined : { w: this.menu.offsetWidth, h: this.menu.offsetHeight };
    const { left, top } = position(r, spot, size, menu, { w: document.documentElement.clientWidth || innerWidth, h: innerHeight });
    this.host.style.cssText = `all:initial;display:block;position:fixed;inset:auto;margin:0;z-index:2147483647;pointer-events:${this.resting ? "none" : "auto"};top:${top}px;left:${left}px`;
  }
  hide() { this.host.style.display = "none"; }
  idle(yes: boolean) {
    this.resting = yes && !!this.menu.hidden && !this.running;
    this.box.classList.toggle("idle", this.resting);
    // What cannot be seen must not catch a click.
    this.host.style.pointerEvents = this.resting ? "none" : "auto";
  }
  remove() { this.host.remove(); }
}

/** Runs in pages only after the user turned on the download button. The app
 *  checks the links of videos that can be seen, but saves only what is chosen. */
export default defineUnlistedScript(() => {
  if (shared.udmMedia) return;
  const buttons = new Map<HTMLMediaElement, Button>();
  let off = false, waiting = false;

  // On YouTube and Facebook the app works with the link of the video's page.
  // Until a click, it is asked only whether website downloads are on.
  const site = siteOf(location.href);
  let state: "none" | "off" | "ready" = "none", asking = false, next = 0, pause = 2000;
  const askState = () => {
    if (asking || Date.now() < next || document.visibilityState !== "visible") return;
    asking = true;
    void send({ type: "websites" }).then((r) => {
      asking = false; next = Infinity;
      if (r.type === "websites") state = r.state;
      // An app that is not open yet can answer later.
      else if (!off && r.type === "error" && r.code !== "bad_request" && r.code !== "version_mismatch") {
        next = Date.now() + pause; setTimeout(redraw, pause + 50); pause = Math.min(pause * 2, 60_000);
      }
      redraw();
    });
  };
  /** The video pages of the players that can be seen. */
  function pages(): Map<HTMLMediaElement, View> {
    const all = new Map<HTMLMediaElement, View>(), here = videoOf(location.href);
    askState();
    if (state === "none") return all;
    const shown = [...media.players].flatMap(([e, p]) => {
      const r = visible(e);
      if (!r) return [];
      const area = Math.max(0, Math.min(r.right, innerWidth) - Math.max(r.left, 0)) * Math.max(0, Math.min(r.bottom, innerHeight) - Math.max(r.top, 0));
      return [{ e, area, encrypted: p.encrypted }];
    }).sort((a, b) => b.area - a.area);
    shown.forEach(({ e, encrypted }, i) => {
      // The address belongs to the main player. Posts name their own video.
      const url = here && !i ? here : site!.name === "Facebook" ? videoNear(e) : undefined;
      if (!url || encrypted) return;
      const title = url === here ? cleanTitle(document.title)?.replace(/ [-|] (YouTube|Facebook)$/, "") : undefined;
      all.set(e, { offers: [{ url, kind: "site", title: title || `${site!.name} video` }], sure: true });
    });
    return all;
  }
  const visible = (e: HTMLMediaElement) => {
    const r = e.getBoundingClientRect();
    return e instanceof HTMLVideoElement && r.width >= 160 && r.height >= 90 && r.bottom >= 40 && r.top <= innerHeight - 30 && r.right > 0 && r.left < innerWidth
      && (e.checkVisibility?.({ visibilityProperty: true, opacityProperty: true }) ?? true) && homeOf(e) ? r : undefined;
  };
  function draw() {
    if (off) return;
    const taken: DOMRect[] = [];
    const seen = document.visibilityState === "visible";
    const own = site ? pages() : undefined;
    const wanted = [...media.players].flatMap(([e, p]) => {
      if (own) {
        const view = own.get(e);
        return view ? [{ e, r: e.getBoundingClientRect(), view }] : [];
      }
      const r = p.view.offers.length ? visible(e) : undefined;
      if (!r) return [];
      if (seen) for (const o of p.view.offers) answers.want(o);
      const offers = p.view.offers.filter((o) => confirmed(answers.get(o)));
      return offers.length ? [{ e, r, view: { offers, sure: p.view.sure } }] : [];
    });
    // Players on top of each other, such as an advert, get one button.
    wanted.sort((a, b) => Number(a.e.paused) - Number(b.e.paused));
    const keep = wanted.filter(({ r }) => {
      if (taken.some((t) => Math.abs(t.top - r.top) < 40 && Math.abs(t.right - r.right) < 120)) return false;
      taken.push(r); return true;
    }).slice(0, 12);
    for (const [e, b] of buttons) if (!keep.some((k) => k.e === e)) {
      // A player that is only scrolled away keeps its panel and progress.
      if ((site || media.players.get(e)?.view.offers.length) && e.isConnected) b.hide();
      else { b.remove(); buttons.delete(e); size.unobserve(e); }
    }
    for (const { e, r, view } of keep) {
      let b = buttons.get(e);
      if (!b) { buttons.set(e, b = new Button(e, answers, act, redraw, stop)); size.observe(e); }
      b.offer(view, own ? view.offers[0]?.title : titleOf(e)); b.place(r);
    }
  }
  const redraw = () => {
    if (waiting || off) return;
    waiting = true;
    requestAnimationFrame(() => { waiting = false; draw(); });
  };
  const act: Actions = {
    options: ({ url }) => send({ type: "options", url }),
    add: ({ url, title }, pick, again) => send({ type: "add", url, title, pick, again }),
    progress: (id) => send({ type: "progress", id }),
  };
  const answers = (shared.udmAnswers = new Answers(act.options, redraw));
  const size = new ResizeObserver(redraw);
  const media = (shared.udmMedia = new PageMedia(redraw));
  const heard = (m: News) => { if (m?.type === "media") media.add(m.items); };
  browser.runtime.onMessage.addListener(heard);
  // In fullscreen the button fades while the mouse rests, like the controls.
  let rest: ReturnType<typeof setTimeout> | undefined;
  const fade = () => {
    clearTimeout(rest);
    for (const b of buttons.values()) b.idle(false);
    if (document.fullscreenElement) rest = setTimeout(() => { for (const b of buttons.values()) b.idle(true); }, 3000);
  };
  const full = () => { for (const b of buttons.values()) b.raise(); redraw(); fade(); };
  const moves = () => { if (document.fullscreenElement) fade(); };
  const LISTENERS: [EventTarget, string, () => void][] = [
    [window, "scroll", redraw], [window, "resize", redraw], [document, "visibilitychange", () => { next = 0; redraw(); }], [document, "fullscreenchange", full], [document, "pointermove", moves],
  ];
  for (const [at, type, f] of LISTENERS) at.addEventListener(type, f, { capture: true, passive: true });
  media.start();
  void browser.runtime.sendMessage({ type: "known", start: performance.timeOrigin })
    .then((items: unknown) => { if (Array.isArray(items)) media.add(items as Item[]); }, () => {});

  function stop() {
    off = true;
    for (const b of buttons.values()) b.remove();
    buttons.clear(); size.disconnect(); answers.stop(); clearTimeout(rest);
    for (const [at, type, f] of LISTENERS) at.removeEventListener(type, f, { capture: true });
  }
  browser.storage.local.onChanged.addListener((c) => {
    if (c.button && c.button.newValue !== true) { stop(); media.stop(); browser.runtime.onMessage.removeListener(heard); }
  });
});
