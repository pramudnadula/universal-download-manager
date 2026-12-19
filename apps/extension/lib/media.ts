import { isWebLink, MEDIA, ownerOf, type Candidate } from "./protocol";

export type Kind = Candidate["kind"];
/** What a loaded resource is:
 *  - `hls`, `dash`: a list that describes a whole stream
 *  - `file`: a complete file that a player loaded by itself
 *  - `fetched`: media that a script loaded. It may be only a piece.
 *  - `piece`: certainly a piece
 *  - `blocked`: belongs to a website whose videos the app may not save */
export type Role = Kind | "fetched" | "piece" | "blocked";
export interface Item { url: string; role: Role; at: number; size?: number }
export interface Offer { url: string; kind: Kind; size?: number; title?: string }

export interface Loaded {
  url: string;
  /** The address after redirects. */
  finalUrl?: string;
  type?: string; size?: number; at: number;
  /** True when a video or audio element asked for it, not a script. */
  byPlayer: boolean;
}

const HLS = /^(application|audio)\/(vnd\.apple\.mpegurl|x-mpegurl|mpegurl)$/;
const PIECE_TYPE = /^(video\/(mp2t|iso\.segment)|audio\/iso\.segment)$/;
const PIECE_NAME = /\.(ts|m4s|m4f|cmfv|cmfa|m2ts)$/i;
const UNCLEAR = /^(|application\/octet-stream|binary\/octet-stream|application\/mp4)$/;
const parse = (url: string) => (isWebLink(url) && URL.canParse(url) ? new URL(url) : undefined);

/** Sorts a loaded resource. Nothing is returned for resources that are not media. */
export function classify(l: Loaded): Item | undefined {
  const link = parse(l.url), final = parse(l.finalUrl ?? l.url);
  if (!link || !final) return undefined;
  const type = (l.type ?? "").split(";")[0]!.trim().toLowerCase();
  const named = (re: RegExp) => re.test(link.pathname) || re.test(final.pathname);
  const role = ((): Role | undefined => {
    if (type === "text/html" || type.startsWith("image/")) return undefined;
    if (HLS.test(type) || named(/\.m3u8$/i)) return "hls";
    if (type === "application/dash+xml" || named(/\.mpd$/i)) return "dash";
    if (PIECE_TYPE.test(type) || named(PIECE_NAME)) return "piece";
    const media = /^(video|audio)\//.test(type) || (UNCLEAR.test(type) && named(MEDIA));
    if (media) return l.byPlayer ? "file" : "fetched";
    // Data without a name or type, loaded by a script, is how many players load pieces.
    return type && UNCLEAR.test(type) && !l.byPlayer ? "piece" : undefined;
  })();
  if (!role) return undefined;
  const blocked = ownerOf(l.url) || ownerOf(final.href);
  return { url: l.url, role: blocked ? "blocked" : role, at: l.at, ...(l.size && l.size > 0 && { size: l.size }) };
}

/** Parts of a link that only prove access for a while. */
const SIGNING = /^(expires?|exp|signature|sig|policy|key-pair-id|hdnts|hdnea|hmac|x-(amz|goog)-.+)$/i;
/** The same media keeps its key when the website only renews its link. */
export function keyOf(url: string): string {
  const u = parse(url);
  if (!u) return url;
  for (const name of [...u.searchParams.keys()]) if (SIGNING.test(name)) u.searchParams.delete(name);
  u.hash = "";
  return u.href;
}
/** When a temporary link stops working, if the link says so. */
export function expiry(url: string): number | undefined {
  const u = parse(url);
  if (!u) return undefined;
  const get = (name: RegExp) => [...u.searchParams].find(([k]) => name.test(k))?.[1];
  const unix = Number(get(/^(expires|exp)$/i));
  // Only plausible times count: 2001 to 2286, in seconds.
  if (Number.isInteger(unix) && unix >= 1e9 && unix < 1e10) return unix * 1000;
  const d = /^(\d{4})(\d\d)(\d\d)T(\d\d)(\d\d)(\d\d)Z$/.exec(get(/^x-(amz|goog)-date$/i) ?? "");
  const seconds = Number(get(/^x-(amz|goog)-expires$/i));
  return d && seconds > 0 ? Date.parse(`${d[1]}-${d[2]}-${d[3]}T${d[4]}:${d[5]}:${d[6]}Z`) + seconds * 1000 : undefined;
}

/** The playlists that an HLS master playlist points to. Undefined if the text
 *  is not HLS, and an empty list for a playlist of pieces. */
export function hlsParts(text: string, base: string): string[] | undefined {
  const lines = text.replace(/^\uFEFF/, "").split(/\r?\n/).map((l) => l.trim());
  if (lines[0] !== "#EXTM3U" && !lines[0]?.startsWith("#EXTM3U ")) return undefined;
  const found: string[] = [];
  lines.forEach((line, i) => {
    if (line.startsWith("#EXT-X-STREAM-INF:")) {
      const next = lines.slice(i + 1).find((l) => l && !l.startsWith("#"));
      if (next) found.push(next);
    } else if (/^#EXT-X-(MEDIA|I-FRAME-STREAM-INF):/.test(line)) {
      const uri = /[:,]URI="([^"]+)"/.exec(line)?.[1];
      if (uri) found.push(uri);
    }
  });
  return [...new Set(found.filter((u) => URL.canParse(u, base)).map((u) => new URL(u, base).href))];
}

/** A player that plays a stream through a script, so its own link says nothing. */
export interface Waiting { since: number; previous?: string; hints: string[] }
export interface Match { keys: string[]; sure: boolean }
const NEAR = 3000;
/** Decides which streams belong to which players. `free` holds streams that no
 *  player has yet, with the time they were last loaded. */
export function assign(players: Waiting[], free: Map<string, number>): Match[] {
  const left = new Map(free);
  const result = players.map((p): Match | undefined => {
    // A player that names its stream in the page is certain.
    const named = p.hints.filter((k) => left.has(k));
    if (named.length !== 1 || players.some((o) => o !== p && o.hints.includes(named[0]!))) return undefined;
    left.delete(named[0]!);
    return { keys: named, sure: true };
  });
  const open = players.filter((_, i) => !result[i]);
  return players.map((p, i) => {
    if (result[i]) return result[i]!;
    const near = [...left].filter(([, at]) => at >= p.since - NEAR).map(([k]) => k);
    if (open.length === 1) {
      if (near.length === 1) return { keys: near, sure: true };
      if (!near.length && p.previous) return { keys: [p.previous], sure: true };
      if (!near.length && left.size === 1) return { keys: [...left.keys()], sure: true };
    } else if (!near.length && p.previous) {
      return { keys: [p.previous], sure: true };
    }
    return { keys: near.length ? near : [...left.keys()], sure: false };
  });
}
