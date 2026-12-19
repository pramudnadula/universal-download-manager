import sites from "./sites.json";

export const HOST = "org.udm.host";

export interface Candidate {
  url: string;
  /** "site" is the page of a video. The app decides whether it can save it. */
  kind: "file" | "hls" | "dash" | "site";
  pageOrigin?: string;
  suggestedName?: string;
  /** The title of the video or page. It names the file. */
  title?: string;
  encryptedMediaSeen: boolean;
}
/** What the app says about a page of a website that it knows. */
export interface SiteInfo {
  name: string; drm: boolean; message: string; title?: string; author?: string; seconds?: number; thumbnail?: string;
  official?: { label: string; url: string };
  /** Missing in answers of an older app. */
  link?: "video" | "post" | "other"; lookupText?: string; officialWay?: string;
  /** Whether the app can save the video of this page. */
  save?: "no" | "off" | "ready" | "open_video";
}
/** One thing that the app can save, as the website describes it. */
export interface Choice {
  id: string; height?: number; fps?: number; format: string; codec?: string; size?: number; exact: boolean; language?: string; name?: string;
}
export interface Options { videos: Choice[]; sounds: Choice[]; subtitles: Choice[]; ffmpegMissing: boolean }
/** What the user chose. Sound without a video means: only the sound. */
export interface Pick { maxHeight?: number; video?: string; sound?: string; subtitle?: string }
/** A download that the extension sent to the app. */
export interface Status { id: string; state: string; received: number; total?: number; name?: string; errorCode?: string }
export type Reply =
  | { type: "status"; status: Status }
  | { type: "options"; options: Options }
  | { type: "duplicate"; id: string; name: string; finished: boolean }
  | { type: "renewed"; used: boolean }
  | { type: "site"; site: SiteInfo | undefined }
  | { type: "websites"; state: "none" | "off" | "ready" }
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
    link: r.link === "video" || r.link === "post" || r.link === "other" ? r.link : undefined,
    lookupText: text(r.lookupText), officialWay: text(r.officialWay),
    save: r.save === "ready" || r.save === "off" || r.save === "open_video" ? r.save : "no",
  };
}

const record = (v: unknown) => (typeof v === "object" && v !== null ? v as Record<string, unknown> : undefined);
function parseChoices(raw: unknown): Choice[] | undefined {
  if (!Array.isArray(raw)) return undefined;
  const text = (v: unknown) => (typeof v === "string" && v ? v.slice(0, 100) : undefined);
  const count = (v: unknown) => (typeof v === "number" && Number.isFinite(v) && v > 0 ? v : undefined);
  const all = raw.map((c) => {
    const r = record(c);
    // An id is sent back unchanged, so it is never shortened.
    if (typeof r?.id !== "string" || typeof r.format !== "string") return undefined;
    return {
      id: r.id, format: r.format.slice(0, 10), height: count(r.height), fps: count(r.fps), codec: text(r.codec), size: count(r.size),
      exact: r.exact === true, language: text(r.language), name: text(r.name),
    };
  });
  return all.every((c) => c !== undefined) ? all : undefined;
}

/** Anything unexpected becomes an error, never a success. */
export function parseReply(raw: unknown, requestId: string): Reply {
  const bad: Reply = { type: "error", code: "bad_reply" };
  if (typeof raw !== "object" || raw === null) return bad;
  const r = raw as Record<string, unknown>;
  if ((r.v !== 1 && r.v !== 2) || r.requestId !== requestId) return bad;
  if (r.type === "ready" && typeof r.approved === "boolean") return { type: "ready", approved: r.approved };
  if (r.type === "accepted" && typeof r.id === "string") return { type: "accepted", id: r.id };
  if (r.type === "error" && typeof r.code === "string") return { type: "error", code: r.code };
  if (r.type === "qualities" && Array.isArray(r.heights) && r.heights.every((h) => Number.isInteger(h) && h > 0))
    return { type: "qualities", heights: r.heights as number[] };
  if (r.type === "options") {
    const o = record(r.options), videos = parseChoices(o?.videos), sounds = parseChoices(o?.sounds), subtitles = parseChoices(o?.subtitles);
    return videos && sounds && subtitles ? { type: "options", options: { videos, sounds, subtitles, ffmpegMissing: o?.ffmpegMissing === true } } : bad;
  }
  if (r.type === "duplicate" && typeof r.id === "string" && typeof r.name === "string" && typeof r.finished === "boolean")
    return { type: "duplicate", id: r.id, name: r.name, finished: r.finished };
  if (r.type === "status" && typeof r.id === "string" && typeof r.state === "string" && typeof r.received === "number" && r.received >= 0)
    return { type: "status", status: {
      id: r.id, state: r.state, received: r.received, total: typeof r.total === "number" && r.total > 0 ? r.total : undefined,
      name: typeof r.name === "string" ? r.name : undefined, errorCode: typeof r.errorCode === "string" ? r.errorCode : undefined,
    } };
  if (r.type === "renewed" && typeof r.used === "boolean") return { type: "renewed", used: r.used };
  if (r.type === "websites" && (r.state === "none" || r.state === "off" || r.state === "ready")) return { type: "websites", state: r.state };
  if (r.type === "site") return { type: "site", site: parseSite(r.site) };
  const v = r.verdict as Record<string, unknown> | undefined;
  if (r.type === "verdict" && typeof v?.message === "string" && typeof v.decision === "string")
    return { type: "verdict", message: v.message, decision: v.decision };
  return bad;
}

export function describe(r: Reply): string {
  if (r.type === "accepted") return "Added to the app.";
  if (r.type === "ready") return r.approved ? "Connected to the app." : "Approve this extension in the app.";
  if (r.type === "duplicate") return r.finished ? `The app already saved this as \u201c${r.name}\u201d.` : `\u201c${r.name}\u201d is already on the app's list.`;
  if (r.type === "qualities" || r.type === "site" || r.type === "options" || r.type === "renewed" || r.type === "status" || r.type === "websites") return "";
  if (r.type === "verdict")
    return r.decision === "needs_confirmation" ? `${r.message} Add the link in the app to confirm.` : r.message;
  switch (r.code) {
    case "not_connected": return "The app is not connected to this browser. Connect it in the app's settings.";
    case "app_not_running": return "Open the Universal Download Manager app, then try again.";
    case "not_approved": return "Approve this extension in the app first.";
    case "version_mismatch": return "Update the app and the extension, then try again.";
    case "reload_page": return "The extension was updated. Reload this page, then try again.";
    case "unreachable": return "The app could not read this stream from the site.";
    case "ffmpeg_missing": return "This video has separate sound and picture. Install FFmpeg, then try again.";
    case "video_unavailable": return "This video is not available. It may be private, removed or limited to some countries.";
    case "site_busy": return "The website refuses more requests for now. Try again later.";
    case "site_failed": return "The app could not read this video. Update yt-dlp in the app's settings, then try again.";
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
/** `tool` is true if the app can save its videos after the user turned that on. */
export interface KnownSite { name: string; drm: boolean; tool: boolean; hosts: string[]; media: string[] }
const KNOWN: KnownSite[] = sites;
/** Pages where a download button is pointless. */
export const SKIPPED = KNOWN.filter((s) => !s.tool).flatMap((s) => s.hosts);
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

export function bytes(n: number): string {
  if (n < 1e6) return `${Math.max(1, Math.round(n / 1e3))} kB`;
  return n < 1e9 ? `${n < 1e7 ? (n / 1e6).toFixed(1) : Math.round(n / 1e6)} MB` : `${(n / 1e9).toFixed(1)} GB`;
}
/** Says how far a download is. `speed` is in bytes per second. */
export function progressText(s: Status, speed = 0): string {
  switch (s.state) {
    case "running": {
      const part = s.total ? `${Math.min(99, Math.floor(s.received / s.total * 100))}%` : s.received ? bytes(s.received) : "Connecting";
      return speed > 0 ? `${part} \u00b7 ${bytes(speed)}/s` : part;
    }
    case "processing": return "Finishing";
    case "completed": return "Saved";
    case "paused": return "Paused in the app";
    case "cancelled": return "Cancelled in the app";
    case "failed": return FAILED[s.errorCode ?? ""] ?? "The download failed. The app shows the reason.";
    default: return "Waiting in the app";
  }
}
const FAILED: Record<string, string> = {
  video_unavailable: "This video is not available.", site_busy: "The website refuses more requests for now. Try again later.",
  site_failed: "The website may have changed. Update yt-dlp in the app's settings.", site_tool_off: "Turn on website downloads in the app's settings.",
  forbidden: "The site refused access. The link may have expired.", expired_link: "The link no longer works. Reload the page.",
  login_or_paywall: "The site requires you to sign in or pay.", drm_protected: "This video is protected by DRM.",
  encrypted_stream: "This stream is encrypted, so it cannot be saved.", live_stream: "This is a live stream. Only finished videos can be saved.",
  network: "The connection failed. Check your internet connection.", disk_full: "The disk is full.",
  ffmpeg_missing: "This video has separate sound and picture. Install FFmpeg, then try again.",
};
export function qualityText(c: Choice, sound = false): string {
  if (sound) return ["Sound only", trackText(c)].filter(Boolean).join(" \u00b7 ");
  return c.height ? `${c.height}p${c.fps && c.fps > 30 ? c.fps : ""}` : c.name ?? "Original";
}
export const sizeText = (c: Choice) => (c.size ? `${c.exact ? "" : "about "}${bytes(c.size)}` : "Unknown");
/** Only what is known, such as "1080p50 \u00b7 MP4 \u00b7 H.264 \u00b7 about 45 MB". */
export function optionText(c: Choice, sound = false): string {
  const size = c.size && sizeText(c);
  return [qualityText(c, sound), c.format.toUpperCase(), c.codec, size].filter(Boolean).join(" \u00b7 ");
}
export function trackText(c: Choice): string {
  let language = c.language;
  try { language = c.language && new Intl.DisplayNames(undefined, { type: "language" }).of(c.language); } catch { /* Not a real code. */ }
  return c.name || language || "";
}

/** A request from the download button inside a page. Pages are not trusted. */
export type Ask = { type: "known"; start: number } | { type: "options"; url: string } | { type: "page" } | { type: "websites" } | { type: "progress"; id: string }
  | { type: "add"; url: string; title?: string; pick?: Pick; again: boolean };
function parsePick(raw: unknown): Pick | undefined {
  const r = record(raw);
  if (!r) return undefined;
  const { maxHeight, video, sound, subtitle } = r, pick: Pick = {};
  if (maxHeight !== undefined) { if (!Number.isInteger(maxHeight) || (maxHeight as number) <= 0) return undefined; pick.maxHeight = maxHeight as number; }
  for (const [k, v] of Object.entries({ video, sound, subtitle })) {
    if (v === undefined) continue;
    if (typeof v !== "string" || v.length > 100) return undefined;
    pick[k as "video"] = v;
  }
  return pick;
}
export function parseAsk(raw: unknown): Ask | undefined {
  if (typeof raw !== "object" || raw === null) return undefined;
  const r = raw as Record<string, unknown>;
  if (r.type === "known") return typeof r.start === "number" && Number.isFinite(r.start) ? { type: "known", start: r.start } : undefined;
  if (r.type === "page") return { type: "page" };
  if (r.type === "websites") return { type: "websites" };
  if (r.type === "progress") return typeof r.id === "string" && /^[\w-]{1,64}$/.test(r.id) ? { type: "progress", id: r.id } : undefined;
  if (typeof r.url !== "string" || !isWebLink(r.url) || !URL.canParse(r.url)) return undefined;
  const title = typeof r.title === "string" ? { title: r.title } : {};
  if (r.type === "options") return { type: "options", url: r.url };
  if (r.type !== "add") return undefined;
  const pick = parsePick(r.pick);
  if (r.pick !== undefined && !pick) return undefined;
  return { type: "add", url: r.url, again: r.again === true, ...title, ...(pick && { pick }) };
}
/** The type of a link that a page may ask for: one this tab loaded as media, or
 *  at least one that is named like media. */
export function kindFor(url: string, seen: { role: string } | undefined): Candidate["kind"] | undefined {
  if (seen?.role === "hls" || seen?.role === "dash") return seen.role;
  if (seen?.role === "file" || seen?.role === "fetched") return "file";
  return !seen && mediaLinks([url]).length ? kindOf(url) : undefined;
}

/** Websites put the number of messages before the title, such as "(3) Film". */
export const cleanTitle = (title: string | undefined) => title?.replace(/^\(\d+\+?\)\s*/, "").replace(/\s+/g, " ").trim().slice(0, 200);
export function candidate(url: string, page: string | undefined, encryptedMediaSeen: boolean, kind = kindOf(url), title?: string): Candidate {
  const name = cleanTitle(title);
  return {
    url, kind, encryptedMediaSeen, ...(name && { title: name }),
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
