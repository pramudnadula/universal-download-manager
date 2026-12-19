export const HOST = "org.udm.host";

export interface Candidate {
  url: string;
  kind: "file" | "hls" | "dash";
  pageOrigin?: string;
  suggestedName?: string;
  encryptedMediaSeen: boolean;
}
export type Reply =
  | { type: "ready"; approved: boolean }
  | { type: "accepted"; id: string }
  | { type: "verdict"; message: string; decision: string }
  | { type: "error"; code: string };

/** Anything unexpected becomes an error, never a success. */
export function parseReply(raw: unknown, requestId: string): Reply {
  const bad: Reply = { type: "error", code: "bad_reply" };
  if (typeof raw !== "object" || raw === null) return bad;
  const r = raw as Record<string, unknown>;
  if (r.v !== 1 || r.requestId !== requestId) return bad;
  if (r.type === "ready" && typeof r.approved === "boolean") return { type: "ready", approved: r.approved };
  if (r.type === "accepted" && typeof r.id === "string") return { type: "accepted", id: r.id };
  if (r.type === "error" && typeof r.code === "string") return { type: "error", code: r.code };
  const v = r.verdict as Record<string, unknown> | undefined;
  if (r.type === "verdict" && typeof v?.message === "string" && typeof v.decision === "string")
    return { type: "verdict", message: v.message, decision: v.decision };
  return bad;
}

export function describe(r: Reply): string {
  if (r.type === "accepted") return "Added to the app.";
  if (r.type === "ready") return r.approved ? "Connected to the app." : "Approve this extension in the app.";
  if (r.type === "verdict")
    return r.decision === "needs_confirmation" ? `${r.message} Add the link in the app to confirm.` : r.message;
  switch (r.code) {
    case "not_connected": return "The app is not connected to this browser. Connect it in the app's settings.";
    case "app_not_running": return "Open the Universal Download Manager app, then try again.";
    case "not_approved": return "Approve this extension in the app first.";
    case "version_mismatch": return "Update the app and the extension, then try again.";
    case "cannot_take_over": return "The app could not get the same file, so the browser kept it.";
    default: return "The app could not accept this download.";
  }
}

const MEDIA = /\.(m3u8|mpd|mp4|m4v|webm|mov|mp3|m4a|ogg|flac|wav)$/i;

export function isWebLink(url: string | undefined): url is string {
  return !!url && /^https?:\/\//i.test(url);
}
export function kindOf(url: string): Candidate["kind"] {
  const path = new URL(url).pathname.toLowerCase();
  return path.endsWith(".m3u8") ? "hls" : path.endsWith(".mpd") ? "dash" : "file";
}
/** Media files among the addresses that a page has loaded. */
export function mediaLinks(urls: string[]): string[] {
  return [...new Set(urls)].filter((u) => isWebLink(u) && URL.canParse(u) && MEDIA.test(new URL(u).pathname));
}
export function candidate(url: string, page: string | undefined, encryptedMediaSeen: boolean): Candidate {
  return {
    url, kind: kindOf(url), encryptedMediaSeen,
    // Only the site, so the app never learns which page was open.
    ...(isWebLink(page) && { pageOrigin: new URL(page).origin }),
  };
}

export interface BrowserDownload {
  url: string; finalUrl?: string; state?: string; incognito?: boolean; byExtensionId?: string; totalBytes?: number;
}
/** Which browser downloads the app may offer to take over. */
export function mayTakeOver(d: BrowserDownload): boolean {
  return isWebLink(d.finalUrl || d.url) && d.state === "in_progress" && !d.incognito && !d.byExtensionId
    && (d.totalBytes === undefined || d.totalBytes < 0 || d.totalBytes >= 1_000_000);
}
