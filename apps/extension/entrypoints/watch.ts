import { browser } from "wxt/browser";
import { PageMedia, shared, titleOf, type View } from "../lib/engine";
import { showLinks, type Actions } from "../lib/list";
import type { Item } from "../lib/media";
import type { Reply } from "../lib/protocol";
import type { News } from "../lib/register";

const STYLE = `
  :host { all: initial; }
  .box { font: 14px/1.4 system-ui, sans-serif; color: #f4f4f5; display: grid; justify-items: end; gap: 6px; }
  .bar, .menu { background: #18181bf0; border: 1px solid #fff3; border-radius: 8px; box-shadow: 0 2px 10px #0006; }
  .bar { display: flex; }
  button { all: unset; box-sizing: border-box; cursor: pointer; padding: 6px 10px; border-radius: 7px; font-weight: 600; }
  button:hover { background: #fff2; } button:focus-visible { outline: 2px solid #5eead4; } button:disabled { opacity: .5; cursor: default; }
  .menu { padding: 10px; width: 300px; max-height: 300px; overflow: auto; display: grid; gap: 8px; }
  [hidden] { display: none !important; }
  ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 8px; } p { margin: 0; } p:empty { display: none; }
  li { display: grid; gap: 4px; } li span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .choices { display: flex; flex-wrap: wrap; gap: 6px; } .choices button { background: #0f766e; } .choices button:hover { background: #115e59; }
  label { display: grid; gap: 2px; width: 100%; } select { font: inherit; color: inherit; background: #27272a; border: 1px solid #fff3; border-radius: 6px; padding: 4px; max-width: 100%; }
`;

const send = async (ask: object): Promise<Reply> => {
  try { return await browser.runtime.sendMessage(ask); } catch { return { type: "error", code: "reload_page" }; }
};
const act: Actions = {
  options: ({ url, title }) => send({ type: "options", url, title }),
  add: ({ url, title }, pick, again) => send({ type: "add", url, title, pick, again }),
};
const make = <K extends keyof HTMLElementTagNameMap>(tag: K, className = "", text = "") =>
  Object.assign(document.createElement(tag), { className, textContent: text });

/** The button and the list of one player. */
class Button {
  private readonly host = document.createElement("div");
  private readonly menu = make("div", "menu");
  private readonly open = make("button", "", "Download");
  private readonly list = make("ul");
  private readonly note = make("p");
  private view: View = { offers: [], sure: true };
  private shown = "";

  constructor(hide: () => void) {
    const root = this.host.attachShadow({ mode: "closed" }), box = make("div", "box"), bar = make("div", "bar"), close = make("button", "", "\u00d7");
    this.open.setAttribute("aria-expanded", "false");
    close.setAttribute("aria-label", "Hide the download buttons on this page");
    this.note.setAttribute("role", "status");
    this.menu.hidden = true;
    bar.append(this.open, close); this.menu.append(this.list, this.note); box.append(bar, this.menu);
    root.append(make("style", "", STYLE), box);
    // Only real clicks count, and the player below must not react to them.
    for (const type of ["click", "dblclick", "mousedown", "mouseup", "pointerdown", "pointerup", "keydown", "keyup"]) {
      root.addEventListener(type, (e) => { if (!e.isTrusted) { e.stopImmediatePropagation(); e.preventDefault(); } }, true);
      this.host.addEventListener(type, (e) => e.stopPropagation());
    }
    this.open.addEventListener("click", () => {
      if (this.menu.hidden) {
        this.note.textContent = this.view.sure ? "" : "This page has several videos, so check the name.";
        showLinks(this.list, this.note, this.view.offers, act);
      }
      this.expand(this.menu.hidden === true);
    });
    box.addEventListener("keydown", (e) => { if (e.key === "Escape") { this.expand(false); this.open.focus(); } });
    close.addEventListener("click", hide);
  }
  private expand(yes: boolean) { this.menu.hidden = !yes; this.open.setAttribute("aria-expanded", String(yes)); }
  offer({ offers, sure }: View, title: string | undefined) {
    const view = { sure, offers: offers.map((o) => ({ ...o, title })) };
    const now = JSON.stringify(view.offers.map((o) => o.url));
    this.view = view;
    if (now !== this.shown) { this.shown = now; this.expand(false); }
  }
  place(r: DOMRect) {
    const shown = r.bottom >= 60 && r.top <= innerHeight - 40;
    this.host.style.cssText = `all:initial;position:fixed;z-index:2147483647;display:${shown ? "block" : "none"};top:${Math.max(8, r.top + 8)}px;right:${Math.max(8, document.documentElement.clientWidth - r.right + 8)}px`;
    if (!this.host.isConnected) document.documentElement.append(this.host);
  }
  remove() { this.host.remove(); }
}

/** Runs in pages only after the user turned on the download button. It sends
 *  nothing to the app until the user clicks, and then only the chosen link. */
export default defineUnlistedScript(() => {
  if (shared.udmMedia) return;
  const buttons = new Map<HTMLMediaElement, Button>();
  let off = false, waiting = false;

  const visible = (e: HTMLMediaElement) => {
    const r = e.getBoundingClientRect();
    return e instanceof HTMLVideoElement && r.width >= 200 && r.height >= 110 && (e.checkVisibility?.({ visibilityProperty: true, opacityProperty: true }) ?? true) ? r : undefined;
  };
  function draw() {
    if (off) return;
    const taken: DOMRect[] = [];
    const wanted = [...media.players].flatMap(([e, p]) => { const r = p.view.offers.length ? visible(e) : undefined; return r ? [{ e, r, view: p.view }] : []; });
    // Players on top of each other, such as an advert, get one button.
    wanted.sort((a, b) => Number(a.e.paused) - Number(b.e.paused));
    const keep = wanted.filter(({ r }) => {
      if (taken.some((t) => Math.abs(t.top - r.top) < 40 && Math.abs(t.right - r.right) < 120)) return false;
      taken.push(r); return true;
    }).slice(0, 12);
    for (const [e, b] of buttons) if (!keep.some((k) => k.e === e)) { b.remove(); buttons.delete(e); size.unobserve(e); }
    for (const { e, r, view } of keep) {
      let b = buttons.get(e);
      if (!b) { buttons.set(e, b = new Button(stop)); size.observe(e); }
      b.offer(view, titleOf(e)); b.place(r);
    }
  }
  const redraw = () => {
    if (waiting || off) return;
    waiting = true;
    requestAnimationFrame(() => { waiting = false; draw(); });
  };
  const size = new ResizeObserver(redraw);
  const media = (shared.udmMedia = new PageMedia(redraw));
  const heard = (m: News) => { if (m?.type === "media") media.add(m.items); };
  browser.runtime.onMessage.addListener(heard);
  for (const t of ["scroll", "resize"]) addEventListener(t, redraw, { capture: true, passive: true });
  media.start();
  void browser.runtime.sendMessage({ type: "known", start: performance.timeOrigin })
    .then((items: unknown) => { if (Array.isArray(items)) media.add(items as Item[]); }, () => {});

  function stop() {
    off = true;
    for (const b of buttons.values()) b.remove();
    buttons.clear(); size.disconnect();
    for (const t of ["scroll", "resize"]) removeEventListener(t, redraw, { capture: true });
  }
  browser.storage.local.onChanged.addListener((c) => {
    if (c.button && c.button.newValue !== true) { stop(); media.stop(); browser.runtime.onMessage.removeListener(heard); }
  });
});
