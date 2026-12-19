import type { Choice, Download, Progress } from "./api";

export function bytes(n: number): string {
  if (n < 1000) return `${n} B`;
  const units = ["kB", "MB", "GB", "TB"];
  let v = n / 1000, i = 0;
  while (v >= 999.95 && i < units.length - 1) { v /= 1000; i++; }
  return `${v < 10 ? v.toFixed(1) : Math.round(v)} ${units[i]}`;
}

export function timeLeft(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return "";
  if (seconds < 60) return `${Math.max(1, Math.round(seconds))} s left`;
  if (seconds < 3600) return `${Math.round(seconds / 60)} min left`;
  return `${Math.floor(seconds / 3600)} h ${Math.round((seconds % 3600) / 60)} min left`;
}

const ERRORS: Record<string, string> = {
  login_or_paywall: "The site requires you to sign in or pay.",
  forbidden: "The site refused access. The link may have expired.",
  expired_link: "The link no longer works. Paste a new link to continue.",
  site_busy: "The site is busy. Try again later.",
  http_error: "The site reported an error.",
  unexpected_page: "This link opens a web page, not a file. Use the direct link to the file, or sign in if the site asks for it.",
  source_changed: "The file keeps changing on the site.",
  bad_range: "The site sent the wrong part of the file.",
  incomplete: "The connection kept ending early.",
  network: "The connection failed. Check your internet connection.",
  insecure_redirect: "The site switched to an unencrypted connection.",
  bad_redirect: "The site redirected to an address that is not supported.",
  private_address: "The link leads to your local network.",
  disk_full: "The disk is full.",
  disk_error: "The file could not be written.",
  checksum_mismatch: "The file is damaged.",
  drm_protected: "This media is protected by DRM and cannot be downloaded.",
  encrypted_stream: "This stream is encrypted and cannot be downloaded.",
  live_stream: "This is a live stream. Only finished media is supported.",
  ffmpeg_missing: "This media has separate sound and video. Install FFmpeg, then try again.",
  ffmpeg_failed: "FFmpeg could not join the sound and video.",
  site_tool_off: "Website downloads are off. Turn them on in Settings, then try again.",
  site_failed: "yt-dlp could not save this video. The website may have changed. Update yt-dlp in Settings, then try again.",
  video_unavailable: "This video is not available. It may be private, removed or limited to some countries.",
  unsupported_format: "This type of stream is not supported.",
  unrecognised_manifest: "The app could not confirm that this stream is unprotected.",
};
export const errorText = (d: Pick<Download, "errorCode" | "errorDetail">) =>
  (d.errorCode && ERRORS[d.errorCode]) || d.errorDetail || "The download failed.";

export function statusLine(d: Download, p?: Progress): string {
  const got = p?.received ?? d.received, total = p?.total ?? d.total;
  const size = total === null ? bytes(got) : `${bytes(got)} of ${bytes(total)}`;
  switch (d.state) {
    case "running": {
      if (!p || p.bytesPerSecond < 1) return `${size} · Connecting`;
      const left = total === null ? "" : ` · ${timeLeft((total - got) / p.bytesPerSecond)}`;
      return `${size} · ${bytes(p.bytesPerSecond)}/s${left}`;
    }
    case "checking": return "Checking";
    case "queued": return d.scheduleId ? `${size} · Waiting for its schedule` : got ? `${size} · Waiting` : "Waiting";
    case "paused": return `${size} · Paused`;
    case "processing": return "Finishing";
    case "completed": return total === null ? "Finished" : bytes(total);
    case "cancelled": return "Cancelled";
    case "failed": return errorText(d);
  }
}

export const clock = (minute: number) =>
  `${String(Math.floor(minute / 60)).padStart(2, "0")}:${String(minute % 60).padStart(2, "0")}`;
export const minuteOf = (clock: string) => {
  const [h = 0, m = 0] = clock.split(":").map(Number);
  return h * 60 + m;
};
export function length(seconds: number): string {
  const two = (n: number) => String(n).padStart(2, "0"), h = Math.floor(seconds / 3600), m = Math.floor(seconds / 60) % 60;
  return h ? `${h}:${two(m)}:${two(seconds % 60)}` : `${m}:${two(seconds % 60)}`;
}
export function trackText(c: Choice): string {
  let language = c.language;
  try { language = c.language && (new Intl.DisplayNames(undefined, { type: "language" }).of(c.language) ?? c.language); } catch { /* Not a real code. */ }
  return c.name || language || "";
}
/** Only what is known, such as "1080p50 · MP4 · H.264 · about 45 MB". */
export function optionText(c: Choice, sound = false): string {
  const main = sound ? "Sound only" : c.height ? `${c.height}p${c.fps && c.fps > 30 ? c.fps : ""}` : c.name ?? "Video";
  return [main, sound && trackText(c), c.format.toUpperCase(), c.codec, c.size && `${c.exact ? "" : "about "}${bytes(c.size)}`].filter(Boolean).join(" · ");
}
/** Streams may offer several qualities. */
export const isStream = (url: string) => URL.canParse(url) && /\.(m3u8|mpd)$/i.test(new URL(url).pathname);
/** Pages of websites whose videos the app can save. */
export const isOn = (url: string, hosts: string[]) => {
  if (!URL.canParse(url)) return false;
  const { hostname, pathname } = new URL(url);
  return pathname !== "/" && hosts.some((h) => hostname === h || hostname.endsWith(`.${h}`));
};
/** One link per line. Other text is ignored. */
export const linksIn = (text: string) =>
  [...new Set(text.split(/\s+/).filter((t) => /^https?:\/\/\S+$/i.test(t)))];
