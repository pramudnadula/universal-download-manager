import { browser } from "wxt/browser";
import { isOn, SITES } from "./button";
import { classify, type Item } from "./media";
import { siteOf } from "./protocol";
import { offerNewer } from "./sent";

/** A media resource and the document that loaded it. */
interface Entry extends Item { frameId: number; documentId?: string }
/** What the background sends to the script in a page. */
export interface News { type: "media"; items: Item[] }

const MOST = 300;
const tabs = new Map<number, Map<string, Entry>>();
const name = (tabId: number) => `media.${tabId}`;

// The browser may stop this script at any time, so the register is also kept in
// the session storage. That is memory: it is gone when the browser closes.
const loaded = browser.storage.session.get().then((all) => {
  for (const [key, list] of Object.entries(all)) {
    const tabId = Number(/^media\.(\d+)$/.exec(key)?.[1]);
    if (Number.isInteger(tabId)) tabs.set(tabId, new Map((list as Entry[]).map((e) => [e.url, e])));
  }
});
const changed = new Set<number>();
let saving = Promise.resolve();
function save(tabId: number) {
  changed.add(tabId);
  saving = saving.then(async () => {
    const now = Object.fromEntries([...changed].filter((t) => tabs.has(t)).map((t) => [name(t), [...tabs.get(t)!.values()]]));
    changed.clear();
    if (Object.keys(now).length) await browser.storage.session.set(now);
  }).catch((e) => console.error("The list of media could not be kept.", e));
}

/** The entry for a link that this tab really loaded. */
export async function known(tabId: number, url: string): Promise<Item | undefined> {
  await loaded;
  return tabs.get(tabId)?.get(url);
}
/** Everything one document has loaded so far. */
export async function ofDocument(tabId: number, frameId: number, documentId: string | undefined, start: number): Promise<Item[]> {
  await loaded;
  return [...(tabs.get(tabId)?.values() ?? [])]
    .filter((e) => e.frameId === frameId && (e.documentId && documentId ? e.documentId === documentId : e.at >= start))
    .map(({ url, role, at, size }) => ({ url, role, at, size }));
}

const privateTabs = new Map<number, boolean>();
async function isPrivate(tabId: number): Promise<boolean> {
  if (!privateTabs.has(tabId)) privateTabs.set(tabId, (await browser.tabs.get(tabId).catch(() => undefined))?.incognito !== false);
  return privateTabs.get(tabId)!;
}

/** Links before a redirect. A player knows only that one. */
const first = new Map<string, string>();
type Redirect = Parameters<Parameters<typeof browser.webRequest.onBeforeRedirect.addListener>[0]>[0];
type Response = Parameters<Parameters<typeof browser.webRequest.onResponseStarted.addListener>[0]>[0];
const onRedirect = (d: Redirect) => {
  if (first.has(d.requestId)) return;
  if (first.size >= 500) first.delete(first.keys().next().value!);
  first.set(d.requestId, d.url);
};
const onResponse = (d: Response) => void note(d);

async function note(d: Response) {
  const url = first.get(d.requestId) ?? d.url;
  first.delete(d.requestId);
  if (d.tabId < 0 || (d.statusCode !== 200 && d.statusCode !== 206)) return;
  const page = (d as { initiator?: string }).initiator ?? (d as { documentUrl?: string }).documentUrl;
  if (siteOf(page)) return;
  const header = (n: string) => d.responseHeaders?.find((h) => h.name.toLowerCase() === n)?.value;
  const total = /\/(\d+)$/.exec(header("content-range") ?? "")?.[1] ?? (d.statusCode === 200 ? header("content-length") : undefined);
  const item = classify({
    url, finalUrl: d.url, type: header("content-type"), size: Number(total) || undefined,
    at: Math.round(d.timeStamp), byPlayer: d.type === "media",
  });
  if (!item || !(await isOn()) || await isPrivate(d.tabId)) return;
  await loaded;
  const list = tabs.get(d.tabId) ?? new Map<string, Entry>();
  tabs.set(d.tabId, list);
  // A player may load the same file that a script loaded. The player is right.
  const old = list.get(url);
  if (old?.role === "file" && item.role === "fetched") item.role = "file";
  list.delete(url);
  list.set(url, { ...item, frameId: d.frameId, documentId: (d as { documentId?: string }).documentId });
  if (list.size > MOST) list.delete(list.keys().next().value!);
  save(d.tabId);
  if (item.role !== "piece" && item.role !== "blocked") void offerNewer(url);
  const news: News = { type: "media", items: [item] };
  // Pages without our script do not answer. They ask for the list when it starts.
  await browser.tabs.sendMessage(d.tabId, news, { frameId: d.frameId }).catch(() => {});
}

/** Watches responses only. Nothing is changed, blocked or sent anywhere. The
 *  permission is optional, so this API may be missing. */
export function watchResponses() {
  const api = browser.webRequest;
  if (!api || api.onResponseStarted.hasListener(onResponse)) return;
  const filter = { urls: SITES, types: ["media", "xmlhttprequest", "other"] as ("media" | "xmlhttprequest" | "other")[] };
  api.onBeforeRedirect.addListener(onRedirect, filter);
  api.onResponseStarted.addListener(onResponse, filter, ["responseHeaders"]);
}
export function forget(tabId: number) {
  tabs.delete(tabId); privateTabs.delete(tabId); changed.delete(tabId);
  saving = saving.then(() => browser.storage.session.remove(name(tabId))).catch(() => {});
}
export function forgetAll() {
  for (const t of [...tabs.keys()]) forget(t);
}
