import { browser } from "wxt/browser";
import { HOST, parseReply, type Candidate, type Reply } from "./protocol";

type Body =
  | { type: "hello"; extensionVersion: string }
  | { type: "inspect"; candidate: Candidate }
  | { type: "propose"; candidate: Candidate; takeOver?: { totalBytes?: number }; maxHeight?: number };

/** Sends one message to the app. Nothing here uses the network. */
async function ask(body: Body, requestId: string = crypto.randomUUID()): Promise<Reply> {
  try {
    const raw: unknown = await browser.runtime.sendNativeMessage(HOST, { v: 1, requestId, ...body });
    return parseReply(raw, requestId);
  } catch {
    return { type: "error", code: "not_connected" };
  }
}

export const hello = () => ask({ type: "hello", extensionVersion: browser.runtime.getManifest().version });
export const inspect = (candidate: Candidate) => ask({ type: "inspect", candidate });
export const propose = (candidate: Candidate, takeOver?: { totalBytes?: number }, maxHeight?: number) =>
  ask({ type: "propose", candidate, ...(takeOver && { takeOver }), ...(maxHeight && { maxHeight }) });
