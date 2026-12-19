import { browser } from "wxt/browser";
import { SKIPPED } from "./protocol";

export const SITES = ["http://*/*", "https://*/*"];
const ID = "video-button";

export const allowed = () => browser.permissions.contains({ origins: SITES });
export async function isOn(): Promise<boolean> {
  const { button } = await browser.storage.local.get("button");
  return button === true && await allowed();
}

async function apply() {
  const on = await isOn();
  const have = (await browser.scripting.getRegisteredContentScripts({ ids: [ID] })).length > 0;
  if (on && !have) {
    await browser.scripting.registerContentScripts([{
      id: ID, js: ["watch.js"], matches: SITES, excludeMatches: SKIPPED.map((s) => `*://*.${s}/*`),
      allFrames: true, runAt: "document_start",
    }]);
  } else if (!on && have) {
    await browser.scripting.unregisterContentScripts({ ids: [ID] });
  }
}
let last = Promise.resolve();
/** Makes the browser match the user's choice. Changes run one after another. */
export function sync(): Promise<void> {
  last = last.then(apply).catch((e) => console.error("The download button could not be changed.", e));
  return last;
}
