import sites from "./sites.json";

export const HOST = "org.udm.host";

export interface Candidate {
  url: string;
  kind: "file" | "hls" | "dash";
  pageOrigin?: string;
  suggestedName?: string;
  encryptedMediaSeen: boolean;
}
/** What the app says about a page of a website that it knows. */
export interface SiteInfo {
  name: string; drm: boolean; message: string; title?: string; author?: string; seconds?: number; thumbnail?: string;
  official?: { label: string; url: string };
}
export type Reply =
  | { type: "site"; site: SiteInfo | undefined }
  | { type: "ready"; approved: boolean }
  | { type: "accepted"; id: string }
  | { type: "verdict"; message: string; decision: string }
  | { type: "qualities"; heights: number[] }
  | { type: "error"; code: string };

function parseSite(raw: unknown): SiteInfo | undefined {
  if (typeof raw !== "object" || raw === null) return undefined;
  const r = raw as Record<string, unknown>, o = r.official as Record<string, unknown> | null | undefined;
  const text = (v: unknown) => (typeof v === "string" && v ? v : undefined);
  const name = text(r.name), message = text(r.message), label = text(o?.label), url = text(o?.url);
  if (!name || !message || typeof r.drm !== "boolean") return undefined;
  return {
    name, message, drm: r.drm, title: text(r.title), author: text(r.author),
    seconds: typeof r.seconds === "number" && r.seconds > 0 ? r.seconds : undefined,
    thumbnail: text(r.thumbnail)?.startsWith("data:image/") ? text(r.thumbnail) : undefined,
    official: label && url?.startsWith("https://") ? { label, url } : undefined,
  };
}

/** Anything unexpected becomes an error, never a success. */
export function parseReply(raw: unknown, requestId: string): Reply {
  const bad: Reply = { type: "error", code: "bad_reply" };
  if (typeof raw !== "object" || raw === null) return bad;
  const r = raw as Record<string, unknown>;
  if (r.v !== 1 || r.requestId !== requestId) return bad;
  if (r.type === "ready" && typeof r.approved === "boolean") return { type: "ready", approved: r.approved };
  if (r.type === "accepted" && typeof r.id === "string") return { type: "accepted", id: r.id };
  if (r.type === "error" && typeof r.code === "string") return { type: "error", code: r.code };
  if (r.type === "qualities" && Array.isArray(r.heights) && r.heights.every((h) => Number.isInteger(h) && h > 0))
    return { type: "qualities", heights: r.heights as number[] };
  if (r.type === "site") return { type: "site", site: parseSite(r.site) };
  const v = r.verdict as Record<string, unknown> | undefined;
  if (r.type === "verdict" && typeof v?.message === "string" && typeof v.decision === "string")
    return { type: "verdict", message: v.message, decision: v.decision };
  return bad;
}

export function describe(r: Reply): string {
  if (r.type === "accepted") return "Added to the app.";
  if (r.type === "ready") return r.approved ? "Connected to the app." : "Approve this extension in the app.";
  if (r.type === "qualities" || r.type === "site") return "";
  if (r.type === "verdict")
    return r.decision === "needs_confirmation" ? `${r.message} Add the link in the app to confirm.` : r.message;
  switch (r.code) {
    case "not_connected": return "The app is not connected to this browser. Connect it in the app's settings.";
    case "app_not_running": return "Open the Universal Download Manager app, then try again.";
    case "not_approved": return "Approve this extension in the app first.";
    case "version_mismatch": return "Update the app and the extension, then try again.";
    case "reload_page": return "The extension was updated. Reload this page, then try again.";
    case "unreachable": return "The app could not read this stream from the site.";
    case "cannot_take_over": return "The app could not get the same file, so the browser kept it.";
    default: return "The app could not accept this download.";
  }
}

export const MEDIA = /\.(m3u8|mpd|mp4|m4v|webm|mov|mp3|m4a|ogg|flac|wav)$/i;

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
/** Websites the app knows. The app's own modules decide; a test there keeps
 *  this list equal to them. */
export interface KnownSite { name: string; drm: boolean; hosts: string[]; media: string[] }
const KNOWN: KnownSite[] = sites;
/** Pages where looking for media is pointless. */
export const SKIPPED = KNOWN.flatMap((s) => s.hosts);
function find(url: string | undefined, hosts: (s: KnownSite) => string[]): KnownSite | undefined {
  if (!isWebLink(url) || !URL.canParse(url)) return undefined;
  const host = new URL(url).hostname;
  return KNOWN.find((s) => hosts(s).some((h) => host === h || host.endsWith(`.${h}`)));
}
export const siteOf = (page: string | undefined) => find(page, (s) => s.hosts);
/** The known website that a media link belongs to. */
export const ownerOf = (link: string) => find(link, (s) => [...s.hosts, ...s.media]);
/** Used when the app cannot answer. */
export const sorry = (s: KnownSite) => s.drm
  ? `${s.name} protects its videos with DRM, so the app cannot save them.`
  : `The app cannot save videos from ${s.name}.`;
/** A GitHub form that contains only the website's name. The user sends it. */
export function reportLink(page: string | undefined): string | undefined {
  if (!isWebLink(page)) return undefined;
  const host = new URL(page).hostname;
  // Names from a private network stay private.
  if (!/^[a-z0-9.-]+\.[a-z][a-z0-9-]+$/.test(host) || /\.(local|localhost|internal|test|lan|home|corp|arpa)$/.test(host)) return undefined;
  return `https://github.com/pramudnadula/universal-download-manager/issues/new?${new URLSearchParams({
    title: `Website support: ${host}`, body: `Please look into supporting ${host}.` })}`;
}
export function length(seconds: number): string {
  const all = Math.round(seconds), two = (n: number) => String(n).padStart(2, "0");
  const [h, m, s] = [Math.floor(all / 3600), Math.floor(all / 60) % 60, all % 60];
  return h ? `${h}:${two(m)}:${two(s)}` : `${m}:${two(s)}`;
}
export function nothingFound(page: { streamed: boolean; frames: boolean }, allSites: boolean): string {
  if (page.streamed)
    return "This website is not supported. It plays its video in pieces and shows no direct link.";
  const more = page.frames && !allSites ? " The player may come from another site. Turn on the download button below to include it." : "";
  return `No direct media links found. Start the video, then try again.${more}`;
}

/** A request from the download button inside a page. Pages are not trusted. */
export type Ask = { type: "known"; start: number } | { type: "inspect"; url: string } | { type: "add"; url: string; height?: number };
export function parseAsk(raw: unknown): Ask | undefined {
  if (typeof raw !== "object" || raw === null) return undefined;
  const r = raw as Record<string, unknown>;
  if (r.type === "known") return typeof r.start === "number" && Number.isFinite(r.start) ? { type: "known", start: r.start } : undefined;
  if (typeof r.url !== "string" || !isWebLink(r.url) || !URL.canParse(r.url)) return undefined;
  if (r.type === "inspect") return { type: "inspect", url: r.url };
  if (r.type !== "add") return undefined;
  if (r.height === undefined) return { type: "add", url: r.url };
  return Number.isInteger(r.height) && (r.height as number) > 0 ? { type: "add", url: r.url, height: r.height as number } : undefined;
}
/** The type of a link that a page may ask for: one this tab loaded as media, or
 *  at least one that is named like media. */
export function kindFor(url: string, seen: { role: string } | undefined): Candidate["kind"] | undefined {
  if (seen?.role === "hls" || seen?.role === "dash") return seen.role;
  if (seen?.role === "file" || seen?.role === "fetched") return "file";
  return !seen && mediaLinks([url]).length ? kindOf(url) : undefined;
}

export function candidate(url: string, page: string | undefined, encryptedMediaSeen: boolean, kind = kindOf(url)): Candidate {
  return {
    url, kind, encryptedMediaSeen,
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
