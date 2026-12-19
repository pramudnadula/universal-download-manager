import { isWebLink, siteOf } from "./protocol";

/** The plain link of the one video that an address names, on websites whose
 *  videos the app can save. The app checks it again. */
export function videoOf(link: string | undefined): string | undefined {
  const site = siteOf(link);
  if (!site?.tool || !isWebLink(link)) return undefined;
  const u = new URL(link), p = u.pathname.split("/").filter(Boolean);
  if (site.name === "YouTube") {
    const id = u.hostname.endsWith("youtu.be") ? p[0] : p[0] === "watch" ? u.searchParams.get("v") : ["shorts", "live", "embed"].includes(p[0]!) ? p[1] : undefined;
    // A player of a whole list has this word in place of an id.
    return id && id !== "videoseries" && /^[\w-]{11}$/.test(id) ? `https://www.youtube.com/watch?v=${id}` : undefined;
  }
  if (u.hostname.endsWith("fb.watch")) return p[0] && /^[\w-]+$/.test(p[0]) ? `https://fb.watch/${p[0]}/` : undefined;
  const id = (p.length === 1 && (p[0] === "watch" || p[0] === "video.php")) ? u.searchParams.get("v")
    : p[0] === "reel" ? p[1] : p[1] === "videos" ? p[3] ?? p[2] : undefined;
  return id && /^\d+$/.test(id) ? `https://www.facebook.com/watch/?v=${id}` : undefined;
}

/** The video that a post in a list of posts names. Nothing is returned if the
 *  post names several, because a wrong video is worse than no button. */
export function videoNear(player: Element): string | undefined {
  let e = player.parentElement;
  for (let up = 0; e && up < 14; up++, e = e.parentElement) {
    if (e.querySelectorAll("video").length > 1) return undefined;
    const own = e.getAttribute("data-video-id");
    if (own && /^\d+$/.test(own)) return videoOf(`https://www.facebook.com/watch/?v=${own}`);
    const all = new Set([...e.querySelectorAll<HTMLAnchorElement>("a[href]")].flatMap((a) => videoOf(a.href) ?? []));
    if (all.size) return all.size === 1 ? [...all][0] : undefined;
  }
  return undefined;
}
