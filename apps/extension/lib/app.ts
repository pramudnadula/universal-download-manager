import { browser } from "wxt/browser";
import { HOST, parseReply, type Candidate, type Pick, type Reply } from "./protocol";

type Body =
  | { type: "hello"; extensionVersion: string }
  | { type: "inspect"; candidate: Candidate }
  | { type: "options"; candidate: Candidate }
  | { type: "describe"; pageUrl: string }
  | { type: "renew"; id: string; url: string }
  | { type: "propose"; candidate: Candidate; takeOver?: { totalBytes?: number }; maxHeight?: number; pick?: Pick; again?: boolean };

/** Sends one message to the app. Nothing here uses the network. */
async function ask(v: 1 | 2, body: Body): Promise<Reply> {
  const requestId = crypto.randomUUID();
  try {
    const raw: unknown = await browser.runtime.sendNativeMessage(HOST, { v, requestId, ...body });
    return parseReply(raw, requestId);
  } catch {
    return { type: "error", code: "not_connected" };
  }
}
const tooOld = (r: Reply) => r.type === "error" && r.code === "version_mismatch";
/** An older app refuses messages with parts that it does not know. */
const plain = ({ title: _, ...rest }: Candidate): Candidate => rest;

export const hello = () => ask(1, { type: "hello", extensionVersion: browser.runtime.getManifest().version });
/** Sends the page's link, so call it only after a click. */
export const describeSite = (pageUrl: string) => ask(1, { type: "describe", pageUrl });
export const renew = (id: string, url: string) => ask(2, { type: "renew", id, url });
/** The browser already started this download, so the app only takes it over. */
export const takeOver = (candidate: Candidate, totalBytes?: number) =>
  ask(1, { type: "propose", candidate: plain(candidate), takeOver: { ...(totalBytes && { totalBytes }) } });

/** Everything the app can save from this link. An older app knows only heights. */
export async function options(candidate: Candidate): Promise<Reply> {
  const r = await ask(2, { type: "options", candidate });
  if (!tooOld(r)) return r;
  const old = await ask(1, { type: "inspect", candidate: plain(candidate) });
  const nothing = old.type === "error" && old.code === "bad_request";
  if (old.type !== "qualities" && !nothing) return old;
  const heights = old.type === "qualities" ? old.heights : [];
  const videos = heights.map((height) => ({ id: "", height, format: "", exact: false }));
  return { type: "options", options: { videos, sounds: [], subtitles: [], ffmpegMissing: false } };
}
export async function propose(candidate: Candidate, pick?: Pick, again = false): Promise<Reply> {
  const r = await ask(2, { type: "propose", candidate, ...(pick && { pick }), ...(again && { again }) });
  return tooOld(r) ? ask(1, { type: "propose", candidate: plain(candidate), ...(pick?.maxHeight && { maxHeight: pick.maxHeight }) }) : r;
}
