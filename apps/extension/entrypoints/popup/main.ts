import { browser } from "wxt/browser";
import { describeSite, hello, options, progress, propose } from "../../lib/app";
import { allowed, isOn, WATCHING } from "../../lib/button";
import { showDownloads, TABLE_STYLE } from "../../lib/list";
import type { Offer } from "../../lib/media";
import { siteFacts } from "../../lib/facts";
import type { Glance } from "../../lib/glance";
import { look, scan } from "../../lib/page";
import { showPanel, type Panel } from "../../lib/panel";
import { candidate, cleanTitle, describe, nothingFound, ownerOf, reportLink, siteOf, sorry, type KnownSite } from "../../lib/protocol";
import { offerNewer, remember } from "../../lib/sent";

document.head.append(Object.assign(document.createElement("style"), { textContent: TABLE_STYLE }));
const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

void hello().then((r) => { $("state").textContent = describe(r); });
void browser.storage.session.get("last").then(({ last }) => {
  const l = last as { text: string } | undefined;
  if (l) { $("last").hidden = false; $("last").textContent = `Last link: ${l.text}`; }
  void browser.action.setBadgeText({ text: "" });
});

const show = (p: Panel) => showPanel($("panel"), p, (url) => void browser.tabs.create({ url }));

/** Asks the app about a website that it knows. */
async function showKnown(url: string, site: KnownSite, title: string | undefined, look: Promise<Glance | undefined>) {
  $("note").textContent = `Asking the app about ${site.name}`;
  const [r, seen] = await Promise.all([describeSite(url), look]);
  $("note").textContent = r.type === "error" && r.code !== "bad_request" ? describe(r) : "";
  const s = r.type === "site" ? r.site : undefined;
  const ready = s?.save === "ready" && !site.drm && !seen?.encrypted;
  show({
    title: s?.title ?? title, author: s?.author, seconds: s?.seconds, picture: s?.thumbnail, link: s?.official,
    ...siteFacts(site, s, seen), text: s?.message ?? sorry(site),
    // The qualities matter most now, so they must not start far below.
    ...(ready && { facts: undefined, link: undefined }),
  });
  const own = s?.title ?? title;
  if (ready) list([{ url, kind: "site", ...(own && { title: own }) }], url, own, false);
}

async function find() {
  $("links").replaceChildren();
  $("panel").hidden = true;
  $("note").textContent = "Looking at this page";
  const [tab] = await browser.tabs.query({ active: true, currentWindow: true });
  if (tab?.id === undefined) return;
  const site = siteOf(tab.url);
  if (site) return showKnown(tab.url!, site, cleanTitle(tab.title), look(tab.id));
  let found;
  try { found = await scan(tab.id); } catch { $("note").textContent = "This page cannot be read."; return; }
  const { title } = tab, { seconds, poster: picture } = found;
  if (found.encrypted && !found.offers.length) {
    $("note").textContent = "";
    return show({ title, state: "Protected by DRM", text: "This page plays DRM-protected media, which the app does not download." });
  }
  if (!found.offers.length) {
    const known = found.known ? siteOf(found.known) ?? ownerOf(found.known) : undefined;
    if (known) return showKnown(found.known!, known, title, Promise.resolve({ videos: 0, encrypted: found.encrypted, framed: true }));
    const url = reportLink(tab.url);
    $("note").textContent = "";
    return show({
      title, state: "No download found", text: nothingFound(found, await allowed()),
      link: url ? { label: "Report this website on GitHub", url } : undefined,
    });
  }
  $("note").textContent = "";
  show({ title, seconds, picture, state: "Media found", text: found.sure ? "The app checks each link before it downloads."
    : "This page has several videos. The extension cannot tell which stream belongs to which, so check the name." });
  // The page may have a newer link to something that the user already sent.
  for (const o of found.offers) void offerNewer(o.url);
  list(found.offers, tab.url, title, true);
}
/** Lists what can be saved. The app reads the options of each offer. */
function list(offers: Offer[], page: string | undefined, title: string | undefined, names: boolean) {
  showDownloads({ list: $("links"), note: $("note"), jobs: $("jobs") }, offers, {
    progress,
    // This question comes before the user chose anything, so it has no title.
    options: (o) => options(candidate(o.url, page, false, o.kind)),
    add: async (o, pick, again) => {
      const r = await propose(candidate(o.url, page, false, o.kind, o.title ?? title), pick, again);
      if (r.type === "accepted" && o.kind !== "site") await remember(r.id, o.url);
      return r;
    },
  }, { names });
}
// Somebody may have turned on the button before it needed this permission.
let missing = false;
void Promise.all([isOn(), browser.permissions.contains(WATCHING)]).then(([on, all]) => { missing = on && !all; });
$("find").addEventListener("click", async () => {
  if (missing) void browser.permissions.request(WATCHING).catch(() => {});
  const b = $<HTMLButtonElement>("find");
  b.disabled = true;
  try { await find(); } finally { b.disabled = false; }
});

const button = $<HTMLInputElement>("button");
void isOn().then((on) => { button.checked = on; });
button.addEventListener("change", async () => {
  const on = button.checked;
  // Saved first, because the browser may close this window to ask the user.
  void browser.storage.local.set({ button: on });
  if (!on) { await browser.permissions.remove(WATCHING); $("button-note").textContent = ""; return; }
  if (!(await browser.permissions.request(WATCHING))) {
    button.checked = false;
    await browser.storage.local.set({ button: false });
    return;
  }
  $("button-note").textContent = "On. Reload pages that are already open.";
});

const capture = $<HTMLInputElement>("capture");
const permission = { permissions: ["downloads" as const] };
void Promise.all([browser.storage.local.get("capture"), browser.permissions.contains(permission)])
  .then(([s, allowed]) => { capture.checked = s.capture === true && allowed; });
capture.addEventListener("change", async () => {
  // The browser asks the user the first time this is switched on.
  if (capture.checked && !(await browser.permissions.request(permission))) capture.checked = false;
  await browser.storage.local.set({ capture: capture.checked });
});
