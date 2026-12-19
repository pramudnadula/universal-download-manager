import { browser } from "wxt/browser";
import { options, progress, propose, takeOver as hand, websites } from "../lib/app";
import { sync } from "../lib/button";
import { scan } from "../lib/page";
import { forget, forgetAll, known, ofDocument, watchResponses } from "../lib/register";
import { remember } from "../lib/sent";
import { videoOf } from "../lib/videos";
import { candidate, cleanTitle, describe, isWebLink, kindFor, mayTakeOver, parseAsk, siteOf, type Reply } from "../lib/protocol";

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
  const r = await hand(candidate(url, d.referrer, false), d.totalBytes > 0 ? d.totalBytes : undefined);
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
    if (info.menuItemId !== MENU) return;
    const direct = info.linkUrl ?? info.srcUrl;
    // Players of known websites have no direct link, but their page has one.
    const url = !isWebLink(direct) && siteOf(info.pageUrl) ? info.pageUrl : direct;
    if (!isWebLink(url)) {
      await report({ type: "verdict", decision: "refused", message: "This item has no direct link. Try Find media in the extension's menu." });
      return;
    }
    let encrypted = false;
    if (tab?.id !== undefined) {
      try { encrypted = (await scan(tab.id)).encrypted; } catch { /* Some browser pages cannot be read. */ }
    }
    // A link may lead to anything, so only a video or sound takes the page's title.
    const media = info.mediaType === "video" || info.mediaType === "audio";
    const r = await propose(candidate(url, info.pageUrl, encrypted, undefined, media ? tab?.title : undefined));
    if (r.type === "accepted") await remember(r.id, url);
    await report(r);
  });
  // The download button inside pages cannot reach the app by itself.
  browser.runtime.onMessage.addListener((raw: unknown, sender, respond: (r: unknown) => void) => {
    const tab = sender.id === browser.runtime.id ? sender.tab : undefined, ask = tab?.id === undefined ? undefined : parseAsk(raw);
    if (!ask) return;
    const answer = async (): Promise<unknown> => {
      const id = tab!.id!;
      if (ask.type === "known") return ofDocument(id, sender.frameId ?? 0, (sender as { documentId?: string }).documentId, ask.start);
      if (ask.type === "page") return { title: cleanTitle(tab!.title), site: isWebLink(tab!.url) ? new URL(tab!.url).hostname : undefined };
      if (ask.type === "progress") return progress(ask.id);
      if (ask.type === "websites") return websites();
      const kind = videoOf(ask.url) === ask.url ? "site" : kindFor(ask.url, await known(id, ask.url));
      if (!kind) return { type: "error", code: "reload_page" } satisfies Reply;
      // This question comes before the user chose anything, so it has no title.
      if (ask.type === "options") return options(candidate(ask.url, tab!.url, false, kind));
      const c = candidate(ask.url, tab!.url, false, kind, ask.title ?? tab!.title);
      const r = await propose(c, ask.pick, ask.again);
      if (r.type === "accepted" && kind !== "site") await remember(r.id, ask.url);
      return r;
    };
    void answer().then(respond, () => respond({ type: "error", code: "failed" }));
    return true;
  });
  watchDownloads();
  watchResponses();
  browser.tabs.onRemoved.addListener(forget);
  browser.permissions.onAdded.addListener(() => { watchDownloads(); watchResponses(); void sync(); });
  browser.permissions.onRemoved.addListener(() => void sync());
  browser.runtime.onStartup.addListener(() => void sync());
  browser.storage.local.onChanged.addListener((c) => { if (!c.button) return;
    if (c.button.newValue !== true) forgetAll();
    void sync(); });
});
