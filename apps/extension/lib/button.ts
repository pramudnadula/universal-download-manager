import { browser } from "wxt/browser";
import { SKIPPED } from "./protocol";

export const SITES = ["http://*/*", "https://*/*"];
const ID = "video-button";

/** The second one lets the extension see the type of each response. */
export const WATCHING = { origins: SITES, permissions: ["webRequest" as const] };
export const allowed = () => browser.permissions.contains({ origins: SITES });
export async function isOn(): Promise<boolean> {
  const { button } = await browser.storage.local.get("button");
  return button === true && await allowed();
}

async function apply() {
  const on = await isOn();
  const have = (await browser.scripting.getRegisteredContentScripts({ ids: [ID] })).length > 0;
  if (on) {
    const script = {
      id: ID, js: ["watch.js"], matches: SITES, excludeMatches: SKIPPED.map((s) => `*://*.${s}/*`),
      allFrames: true, runAt: "document_start" as const,
    };
    // The list of skipped websites may have changed since the last time.
    if (have) await browser.scripting.updateContentScripts([script]);
    else await browser.scripting.registerContentScripts([script]);
  } else if (have) {
    await browser.scripting.unregisterContentScripts({ ids: [ID] });
  }
}
let last = Promise.resolve();
/** Makes the browser match the user's choice. Changes run one after another. */
export function sync(): Promise<void> {
  last = last.then(apply).catch((e) => console.error("The download button could not be changed.", e));
  return last;
}
