import { browser } from "wxt/browser";
import { hello, propose } from "../../lib/app";
import { scan } from "../../lib/page";
import { candidate, describe } from "../../lib/protocol";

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
  let found;
  try { found = await scan(tab.id); } catch { $("note").textContent = "This page cannot be read."; return; }
  if (found.encrypted) { $("note").textContent = "This page plays DRM-protected media, which the app does not download."; return; }
  $("note").textContent = found.links.length ? "" : "No direct media links found. Start the video, then try again.";
  for (const url of found.links.slice(0, 20)) {
    const li = document.createElement("li"), name = document.createElement("span"), add = document.createElement("button");
    name.textContent = decodeURIComponentSafe(new URL(url).pathname.split("/").pop() || url);
    name.title = url;
    add.textContent = "Download";
    add.addEventListener("click", async () => {
      add.disabled = true;
      const r = await propose(candidate(url, tab.url, false));
      $("note").textContent = describe(r);
      add.disabled = r.type === "accepted";
    });
    li.append(name, add);
    $("links").append(li);
  }
});
function decodeURIComponentSafe(s: string) { try { return decodeURIComponent(s); } catch { return s; } }

const capture = $<HTMLInputElement>("capture");
const permission = { permissions: ["downloads" as const] };
void Promise.all([browser.storage.local.get("capture"), browser.permissions.contains(permission)])
  .then(([s, allowed]) => { capture.checked = s.capture === true && allowed; });
capture.addEventListener("change", async () => {
  // The browser asks the user the first time this is switched on.
  if (capture.checked && !(await browser.permissions.request(permission))) capture.checked = false;
  await browser.storage.local.set({ capture: capture.checked });
});
