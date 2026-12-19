import { browser } from "wxt/browser";
import { hello, inspect, propose } from "../../lib/app";
import { allowed, isOn, SITES } from "../../lib/button";
import { showLinks } from "../../lib/list";
import { scan } from "../../lib/page";
import { candidate, describe, nothingFound, whyNot } from "../../lib/protocol";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

void hello().then((r) => { $("state").textContent = describe(r); });
void browser.storage.session.get("last").then(({ last }) => {
  const l = last as { text: string } | undefined;
  if (l) { $("last").hidden = false; $("last").textContent = `Last link: ${l.text}`; }
  void browser.action.setBadgeText({ text: "" });
});

$("find").addEventListener("click", async () => {
  $("links").replaceChildren();
  const [tab] = await browser.tabs.query({ active: true, currentWindow: true });
  if (tab?.id === undefined) return;
  const no = whyNot(tab.url);
  if (no) { $("note").textContent = no; return; }
  let found;
  try { found = await scan(tab.id); } catch { $("note").textContent = "This page cannot be read."; return; }
  if (found.encrypted) { $("note").textContent = "This page plays DRM-protected media, which the app does not download."; return; }
  $("note").textContent = found.links.length ? "" : nothingFound(found, await allowed());
  const c = (url: string) => candidate(url, tab.url, false);
  showLinks($("links"), $("note"), found.links, {
    inspect: (url) => inspect(c(url)),
    add: (url, height) => propose(c(url), undefined, height),
  });
});

const button = $<HTMLInputElement>("button");
void isOn().then((on) => { button.checked = on; });
button.addEventListener("change", async () => {
  const on = button.checked;
  // Saved first, because the browser may close this window to ask the user.
  void browser.storage.local.set({ button: on });
  if (!on) { await browser.permissions.remove({ origins: SITES }); $("button-note").textContent = ""; return; }
  if (!(await browser.permissions.request({ origins: SITES }))) {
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
