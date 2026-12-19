import { browser } from "wxt/browser";
import { inspect, propose } from "../lib/app";
import { sync } from "../lib/button";
import { scan } from "../lib/page";
import { candidate, describe, isWebLink, mayTakeOver, parseAsk, type Reply } from "../lib/protocol";

const MENU = "send-to-app";

async function report(r: Reply) {
  const ok = r.type === "accepted";
  await browser.storage.session.set({ last: { ok, text: describe(r) } });
  await browser.action.setBadgeBackgroundColor({ color: ok ? "#0f766e" : "#b42318" });
  await browser.action.setBadgeText({ text: ok ? "OK" : "!" });
}

async function takeOver(d: Browser.downloads.DownloadItem) {
  const { capture } = await browser.storage.local.get("capture");
  if (capture !== true || !mayTakeOver(d)) return;
  // Pause first, so the file cannot finish in the browser and arrive twice.
  try { await browser.downloads.pause(d.id); } catch { return; }
  const url = d.finalUrl || d.url;
  const r = await propose(candidate(url, d.referrer, false), d.totalBytes > 0 ? { totalBytes: d.totalBytes } : {});
  if (r.type === "accepted") {
    await browser.downloads.cancel(d.id);
    await browser.downloads.erase({ id: d.id });
    await report(r);
  } else {
    await browser.downloads.resume(d.id);
  }
}
const onCreated = (d: Browser.downloads.DownloadItem) => void takeOver(d);
/** The downloads permission is optional, so this API may be missing. */
function watchDownloads() {
  if (browser.downloads && !browser.downloads.onCreated.hasListener(onCreated)) browser.downloads.onCreated.addListener(onCreated);
}

export default defineBackground(() => {
  browser.runtime.onInstalled.addListener(() => {
    // An update removes the scripts that were registered before.
    void sync();
    browser.contextMenus.removeAll().then(() => browser.contextMenus.create({
      id: MENU, title: "Download with Universal Download Manager", contexts: ["link", "image", "video", "audio"],
    }));
  });
  browser.contextMenus.onClicked.addListener(async (info, tab) => {
    const url = info.linkUrl ?? info.srcUrl;
    if (info.menuItemId !== MENU) return;
    if (!isWebLink(url)) {
      await report({ type: "verdict", decision: "refused", message: "This item has no direct link. Try Find media in the extension's menu." });
      return;
    }
    let encrypted = false;
    if (tab?.id !== undefined) {
      try { encrypted = (await scan(tab.id)).encrypted; } catch { /* Some browser pages cannot be read. */ }
    }
    await report(await propose(candidate(url, info.pageUrl, encrypted)));
  });
  // The download button inside pages cannot reach the app by itself.
  browser.runtime.onMessage.addListener((raw: unknown, sender, respond: (r: Reply) => void) => {
    const ask = sender.id === browser.runtime.id && sender.tab ? parseAsk(raw) : undefined;
    if (!ask) return;
    const c = candidate(ask.url, sender.tab?.url, false);
    void (ask.type === "inspect" ? inspect(c) : propose(c, undefined, ask.height)).then(respond);
    return true;
  });
  watchDownloads();
  browser.permissions.onAdded.addListener(() => { watchDownloads(); void sync(); });
  browser.permissions.onRemoved.addListener(() => void sync());
  browser.runtime.onStartup.addListener(() => void sync());
  browser.storage.local.onChanged.addListener((c) => { if (c.button) void sync(); });
});
