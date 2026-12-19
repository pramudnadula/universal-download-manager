import { browser } from "wxt/browser";
import { showLinks, type Actions } from "../lib/list";
import type { Watched } from "../lib/page";
import { mediaLinks, pick, type Ask, type Reply } from "../lib/protocol";

const STYLE = `
  :host { all: initial; }
  .box { font: 14px/1.4 system-ui, sans-serif; color: #f4f4f5; display: grid; justify-items: end; gap: 6px; }
  .bar, .menu { background: #18181bf0; border: 1px solid #fff3; border-radius: 8px; box-shadow: 0 2px 10px #0006; }
  .bar { display: flex; }
  button { all: unset; box-sizing: border-box; cursor: pointer; padding: 6px 10px; border-radius: 7px; font-weight: 600; }
  button:hover { background: #fff2; } button:focus-visible { outline: 2px solid #5eead4; } button:disabled { opacity: .5; cursor: default; }
  .menu { padding: 10px; width: 260px; max-height: 260px; overflow: auto; display: grid; gap: 8px; }
  [hidden] { display: none !important; }
  ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 8px; } p { margin: 0; } p:empty { display: none; }
  li { display: grid; gap: 4px; } li span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .choices { display: flex; flex-wrap: wrap; gap: 6px; } .choices button { background: #0f766e; } .choices button:hover { background: #115e59; }
`;

/** Runs in pages only after the user turned on the download button. It sends
 *  nothing until the user clicks, and then only the chosen link. */
export default defineUnlistedScript(() => {
  const shared = globalThis as { udmWatched?: Watched };
  if (shared.udmWatched) return;
  const watched: Watched = (shared.udmWatched = { seen: new Map(), encrypted: false });
  let off = false, video: HTMLVideoElement | undefined, shown: string[] = [];

  const host = document.createElement("div"), root = host.attachShadow({ mode: "closed" });
  const make = <K extends keyof HTMLElementTagNameMap>(tag: K, className = "", text = "") =>
    Object.assign(document.createElement(tag), { className, textContent: text });
  const style = make("style", "", STYLE), box = make("div", "box"), bar = make("div", "bar"), menu = make("div", "menu");
  const open = make("button", "", "Download"), close = make("button", "", "\u00d7");
  const list = make("ul"), note = make("p");
  open.setAttribute("aria-expanded", "false");
  close.setAttribute("aria-label", "Hide the download button on this page");
  note.setAttribute("role", "status");
  menu.hidden = true;
  bar.append(open, close); menu.append(list, note); box.append(bar, menu); root.append(style, box);

  // Only real clicks count, and the player below must not react to them.
  for (const type of ["click", "dblclick", "mousedown", "mouseup", "pointerdown", "pointerup", "keydown", "keyup"]) {
    root.addEventListener(type, (e) => { if (!e.isTrusted) { e.stopImmediatePropagation(); e.preventDefault(); } }, true);
    host.addEventListener(type, (e) => e.stopPropagation());
  }
  const send = async (ask: Ask): Promise<Reply> => {
    try { return await browser.runtime.sendMessage(ask); } catch { return { type: "error", code: "reload_page" }; }
  };
  const act: Actions = {
    inspect: (url) => send({ type: "inspect", url }),
    add: (url, height) => send({ type: "add", url, ...(height && { height }) }),
  };
  const expand = (yes: boolean) => { menu.hidden = !yes; open.setAttribute("aria-expanded", String(yes)); };
  open.addEventListener("click", () => {
    if (menu.hidden) { note.textContent = ""; showLinks(list, note, shown, act); }
    expand(menu.hidden === true);
  });
  box.addEventListener("keydown", (e) => { if (e.key === "Escape") { expand(false); open.focus(); } });
  close.addEventListener("click", () => stop());

  const area = (v: HTMLVideoElement) => { const r = v.getBoundingClientRect(); return r.width >= 200 && r.height >= 110 ? r.width * r.height : 0; };
  const sources = () => [...document.querySelectorAll<HTMLMediaElement>("video, audio")]
    .flatMap((p) => [p.currentSrc, ...[...p.querySelectorAll("source")].map((s) => s.src)]);

  function draw() {
    if (off) return;
    const videos = [...document.querySelectorAll("video")];
    watched.encrypted ||= videos.some((v) => v.mediaKeys !== null);
    video = videos.filter(area).sort((a, b) => area(b) - area(a))[0];
    const links = video && !watched.encrypted ? pick([...watched.seen.keys()], sources()) : [];
    if (links.join("\n") !== shown.join("\n")) { shown = links; expand(false); }
    if (!video || !links.length) { host.remove(); return; }
    const r = video.getBoundingClientRect();
    host.style.cssText = `all:initial;position:fixed;z-index:2147483647;top:${Math.max(8, r.top + 8)}px;right:${Math.max(8, document.documentElement.clientWidth - r.right + 8)}px`;
    host.hidden = r.bottom < 60 || r.top > innerHeight - 40;
    host.style.display = host.hidden ? "none" : "block";
    if (!host.isConnected) document.documentElement.append(host);
  }
  let waiting = false;
  const redraw = () => {
    if (waiting || off) return;
    waiting = true;
    requestAnimationFrame(() => { waiting = false; draw(); });
  };

  const record = (urls: string[]) => {
    for (const u of mediaLinks(urls)) if (watched.seen.size < 200 && !watched.seen.has(u)) watched.seen.set(u, performance.now());
    redraw();
  };
  const observer = new PerformanceObserver((l) => record(l.getEntries().map((e) => e.name)));
  observer.observe({ type: "resource", buffered: true });
  const locked = () => { watched.encrypted = true; redraw(); };
  // On sites that change the video without a new page, older links are wrong.
  // Without a new address it may be an advert, so the links stay.
  let address = location.href;
  const emptied = () => {
    if (location.href !== address) {
      address = location.href;
      for (const [u, at] of watched.seen) if (performance.now() - at > 3000) watched.seen.delete(u);
    }
    watched.encrypted = false;
    redraw();
  };
  const size = new ResizeObserver(redraw);
  const started = (e: Event) => { if (e.target instanceof HTMLVideoElement) size.observe(e.target); redraw(); };
  document.addEventListener("encrypted", locked, true);
  document.addEventListener("emptied", emptied, true);
  for (const t of ["loadedmetadata", "play", "playing"]) document.addEventListener(t, started, true);
  for (const t of ["scroll", "resize"]) addEventListener(t, redraw, { capture: true, passive: true });

  function stop() {
    off = true;
    host.remove(); observer.disconnect(); size.disconnect();
    for (const t of ["scroll", "resize"]) removeEventListener(t, redraw, { capture: true });
  }
  browser.storage.local.onChanged.addListener((c) => { if (c.button && c.button.newValue !== true) stop(); });
});
