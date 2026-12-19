// A small video website on this computer. Every host name leads here.
import { createServer } from "node:https";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";

const find = createRequire(import.meta.url);
const library = { "/hls.js": find.resolve("hls.js").replace(/[^/\\]+$/, "hls.min.js"), "/dash.js": new URL("../node_modules/dashjs/dist/modern/umd/dash.all.min.js", import.meta.url) };
const TYPES = { mp4: "video/mp4", webm: "video/webm", m3u8: "application/vnd.apple.mpegurl", mpd: "application/dash+xml", ts: "video/mp2t", m4s: "video/iso.segment" };

const head = `<!doctype html><meta charset=utf-8><style>body{margin:0}video{width:400px;height:225px;display:block}iframe{border:0;width:420px;height:400px}</style><script src=/hls.js></script><script src=/dash.js></script><script>
const add = (to = document.body, attrs = {}) => { const v = document.createElement("video"); v.muted = v.loop = v.autoplay = true; for (const [k, x] of Object.entries(attrs)) v.setAttribute(k, x); to.append(v); return v; };
const hls = (url, v = add(), options = {}) => { const h = new Hls(options); h.loadSource(url); h.attachMedia(v); h.on(Hls.Events.MANIFEST_PARSED, () => v.play()); v.hls = h; return v; };
const dash = (url, v = add()) => { const d = dashjs.MediaPlayer().create(); d.initialize(v, url, true); return v; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const plays = (v) => new Promise((r) => { const t = setInterval(() => v.currentTime > 0.2 && (clearInterval(t), r()), 50); });
const pieces = async (v, names) => { const m = new MediaSource(); v.src = URL.createObjectURL(m); await new Promise((r) => m.addEventListener("sourceopen", r, { once: true }));
  const b = m.addSourceBuffer('video/mp4; codecs="avc1.42c01e,mp4a.40.2"'); for (const n of names) { const d = await (await fetch(n)).arrayBuffer(); b.appendBuffer(d); await new Promise((r) => b.addEventListener("updateend", r, { once: true })); } m.endOfStream(); v.play().catch(() => {}); };
</script><body>`;
const page = (script) => `${head}<script>(async () => { ${script} })()</script>`;
const PARTS = `["/p/init.mp4","/p/0.mp4","/p/1.mp4","/p/2.mp4","/p/3.mp4"]`;

export const pages = {
  "/direct": page(`add().src = "/v.mp4"`),
  "/direct-no-ending": page(`add().src = "/file?id=1"`),
  "/direct-redirect": page(`add().src = "/go/v.mp4"`),
  "/formats": `${head}<video muted loop autoplay><source src="/v.webm" type="video/webm"><source src="/v.mp4" type="video/mp4"></video>`,
  "/hls": page(`hls("/a/master.m3u8")`),
  "/film": page(`document.title = "(2) A film"; hls("/play?id=a&n=film")`),
  "/film-dash": page(`document.title = "Another film"; dash("/d/manifest.mpd?n=film")`),
  "/film-popup": page(`document.title = "A film for the window"; hls("/a/master.m3u8?n=popup")`),
  "/film-b": page(`hls("/play?id=b")`),
  "/film-full": page(`const d = document.createElement("div"); document.body.append(d); const v = add(d); hls("/b/master.m3u8?n=full", v); v.onclick = () => d.requestFullscreen()`),
  "/film-full-part": page(`const h = document.createElement("div"); document.body.append(h); const s = h.attachShadow({ mode: "open" }), d = document.createElement("div"); s.append(d); const v = add(d); hls("/b/master.m3u8?n=part", v); v.onclick = () => d.requestFullscreen()`),
  "/film-full-bare": page(`const v = hls("/b/master.m3u8?n=bare"); v.onclick = () => document.fullscreenElement ? document.exitFullscreen() : v.requestFullscreen()`),
  "/slow-file": page(`document.title = "A slow film"; add().src = "/slow/v.mp4"`),
  "/guarded": page(`document.title = "A guarded film"; add().src = "/v.mp4?Expires=4000000000&Signature=1&n=guard"`),
  "/locked": page(`const v = add(); v.src = "/v.mp4"; await plays(v); v.removeAttribute("src"); hls("/locked/q0.m3u8", v)`),
  "/broadcast": page(`const v = add(); v.src = "/v.mp4"; await plays(v); v.removeAttribute("src"); hls("/live/q0.m3u8", v)`),
  "/compact": page(`const v = add(); v.style.cssText = "width:200px;height:112px"; v.src = "/v.mp4"`),
  "/corner": page(`const v = add(); v.src = "/v.mp4"; const b = document.createElement("button"); b.textContent = "Cast"; b.style.cssText = "position:absolute;top:6px;left:330px;width:60px;height:30px"; b.onclick = () => { document.title = "cast" }; document.body.append(b)`),
  "/dialog": page(`const d = document.createElement("dialog"); document.body.append(d); d.showModal(); add(d).src = "/v.mp4"`),
  "/titled": page(`document.title = "All films"; add(document.body, { title: "Summer by the sea" }).src = "/v.mp4"`),
  "/renewed-later": page(`hls("/a/master.m3u8?Expires=4000000000&Signature=1")`),
  "/hls-no-ending": page(`document.title = "(2) A film"; hls("/play?id=a")`),
  "/hls-single": page(`hls("/a/q0.m3u8")`),
  "/hls-quality": page(`const v = hls("/a/master.m3u8"); await plays(v); v.hls.currentLevel = 0; await sleep(700); v.hls.currentLevel = 1; await sleep(700); v.hls.currentLevel = 0`),
  "/dash": page(`dash("/d/manifest.mpd")`),
  "/dash-no-ending": page(`dash("/play?id=d")`),
  "/several": page(`add().src = "/v.mp4"; dash("/d/manifest.mpd", add(document.body, { "data-src": "/d/manifest.mpd" })); hls("/a/master.m3u8")`),
  "/two-unclear": page(`hls("/a/master.m3u8"); hls("/b/master.m3u8")`),
  "/two-named": page(`hls("/a/master.m3u8", add(document.body, { "data-src": "/a/master.m3u8" })); hls("/b/master.m3u8", add(document.body, { "data-src": "/b/master.m3u8" }))`),
  "/second-later": page(`await plays(hls("/a/master.m3u8")); await sleep(1500); hls("/b/master.m3u8")`),
  "/next-preloaded": page(`await plays(hls("/a/master.m3u8")); await sleep(1500); await fetch("/b/master.m3u8")`),
  "/late": page(`await sleep(1500); const box = document.createElement("div"); document.body.append(box); hls("/a/master.m3u8", add(box))`),
  "/replaced": page(`const v = hls("/a/master.m3u8"); await plays(v); await sleep(1500); v.hls.destroy(); v.remove(); hls("/b/master.m3u8"); document.title = "done"`),
  "/removed": page(`const v = hls("/a/master.m3u8"); await plays(v); await sleep(1800); v.hls.destroy(); v.remove(); document.title = "done"`),
  "/watch/1": page(`const v = hls("/a/master.m3u8"); await plays(v); await sleep(3500); history.pushState(0, "", "/watch/2"); v.hls.destroy(); hls("/b/master.m3u8", v); document.title = "done"`),
  "/show/1": page(`const v = hls("/a/master.m3u8"); await plays(v); await sleep(3500); history.pushState(0, "", "/show/2"); v.hls.destroy(); await pieces(v, ${PARTS}); document.title = "done"`),
  "/advert": page(`const v = hls("/a/master.m3u8"); await plays(v); await sleep(1500); v.hls.detachMedia(); await pieces(v, ${PARTS}); await sleep(1500); v.hls.attachMedia(v); await plays(v); document.title = "done"`),
  "/shadow": page(`class P extends HTMLElement { connectedCallback() { hls("/a/master.m3u8", add(this.attachShadow({ mode: "open" }))) } } customElements.define("x-player", P); await sleep(600); document.body.append(document.createElement("x-player"))`),
  "/shadow-closed": page(`class P extends HTMLElement { connectedCallback() { hls("/a/master.m3u8", add(this.attachShadow({ mode: "closed" }))) } } customElements.define("x-player", P); document.body.append(document.createElement("x-player"))`),
  "/outer": `${head}<iframe src="https://player.test/inner" allow="autoplay; fullscreen"></iframe>`,
  "/inner": page(`hls("https://media.test/a/master.m3u8")`),
  "/drm": page(`const a = await navigator.requestMediaKeySystemAccess("org.w3.clearkey", [{ initDataTypes: ["cenc"], videoCapabilities: [{ contentType: 'video/mp4; codecs="avc1.42E01E"' }] }]); const v = add(); await v.setMediaKeys(await a.createMediaKeys()); hls("/a/master.m3u8", v)`),
  "/drm-beside": page(`const a = await navigator.requestMediaKeySystemAccess("org.w3.clearkey", [{ initDataTypes: ["cenc"], videoCapabilities: [{ contentType: 'video/mp4; codecs="avc1.42E01E"' }] }]); const v = add(); await v.setMediaKeys(await a.createMediaKeys()); hls("/a/master.m3u8", v); add().src = "/v.mp4"`),
  "/expired": page(`hls("/a/master.m3u8?Expires=1700000000&Signature=x")`),
  "/renewed": page(`const v = hls("/a/master.m3u8?Expires=4000000000&Signature=1"); await plays(v); await sleep(1500); await fetch("/a/master.m3u8?Expires=4000000600&Signature=2"); document.title = "done"`),
  "/pieces": page(`await pieces(add(), ${PARTS})`),
  "/pieces-unnamed": page(`await pieces(add(), ${PARTS}.map((p) => "/raw?p=" + p))`),
  "/whole": page(`const v = add(); v.src = URL.createObjectURL(await (await fetch("/v.mp4")).blob())`),
  "/worker": page(`const w = new Worker(URL.createObjectURL(new Blob(['onmessage = async (e) => postMessage(await (await fetch(e.data)).text())']))); w.postMessage(location.origin + "/play?id=a"); await new Promise((r) => { w.onmessage = r }); await pieces(add(), ${PARTS}.map((p) => "/raw?p=" + p))`),
  "/camera": page(`const c = document.createElement("canvas"); c.getContext("2d").fillRect(0, 0, 9, 9); const v = add(); v.srcObject = c.captureStream(5); v.play()`),
  "/known-media": page(`hls("https://video.twimg.com/a/master.m3u8"); add().src = "https://video.twimg.com/v.mp4"`),
  "/fullscreen": page(`const v = hls("/a/master.m3u8"); v.onclick = () => v.requestFullscreen()`),
  "/small": page(`const v = add(); v.style.cssText = "width:120px;height:68px"; v.src = "/v.mp4"`),
  "/large": page(`const box = document.createElement("div"); for (let i = 0; i < 20000; i++) { const d = document.createElement(i % 50 ? "span" : "x-item"); d.textContent = i; box.append(d); } add().src = "/v.mp4"; document.body.append(box); setInterval(() => { box.firstChild.remove(); box.append(document.createElement("i")); }, 20)`),
  "/text": `${head}<p>No media here.</p>`,
  "/blog": `${head}<iframe src="https://player.vimeo.com/video/1084537"></iframe>`,
  "/framed": `${head}<iframe src="https://consent.dailymotion.com/index.html"></iframe><iframe src="https://geo.dailymotion.com/player/x1.html"></iframe>`,
  "/consent": `${head}<iframe src="https://consent.dailymotion.com/index.html"></iframe>`,
  "/shorts/ScMzIvxBSi4": page(`document.title = "(3) A short film - YouTube"; hls("/a/master.m3u8"); window.leave = (to) => history.pushState(0, "", to);`),
  "/embed/aqz-KE-bpKQ": page(`hls("/a/master.m3u8")`),
  "/embed/drmdrmdrm00": page(`const a = await navigator.requestMediaKeySystemAccess("org.w3.clearkey", [{ initDataTypes: ["cenc"], videoCapabilities: [{ contentType: 'video/mp4; codecs="avc1.42E01E"' }] }]); const v = add(); await v.setMediaKeys(await a.createMediaKeys()); hls("/a/master.m3u8", v)`),
  "/embeds": `${head}<h1>A blog</h1><iframe src="https://www.youtube.com/embed/aqz-KE-bpKQ" allow="autoplay"></iframe>`,
  "/feed": page(`for (const links of [["/reel/111/?s=1", "/someone"], ["/someone"], ["/reel/222/", "/reel/333/"]]) { const post = document.createElement("div"), inner = document.createElement("div"); post.append(inner); for (const l of links) { const a = document.createElement("a"); a.href = l; a.textContent = l; post.append(a); } document.body.append(post); hls("/a/master.m3u8", add(inner)); }`),
  "/watch": `${head}<p>A page of a known website.</p>`,
  "/video/1084537": page(`hls("https://vod.vimeocdn.com/a/master.m3u8")`),
};

/** Signatures that the website no longer accepts from the app. */
export const refused = new Set();

export async function startSite(media, key, cert) {
  const files = new Map();
  const read = (path) => { if (!files.has(path)) files.set(path, readFileSync(path)); return files.get(path); };
  const server = createServer({ key, cert }, async (q, s) => {
    const u = new URL(q.url, `https://${q.headers.host}`);
    let path = u.pathname, type = TYPES[path.split(".").pop()];
    const answer = (status, headers, body) => { s.writeHead(status, { "access-control-allow-origin": "*", ...headers }); s.end(body); };
    if (refused.has(u.searchParams.get("Signature")) && q.headers["user-agent"]?.startsWith("Universal")) return answer(403, {}, "");
    if (/^\/(locked|live)\//.test(path)) {
      const text = read(`${media}/a/q0.m3u8`).toString().replace(/^(q0\d*\.ts)$/gm, "/a/$1");
      return answer(200, { "content-type": TYPES.m3u8 }, path.startsWith("/live") ? text.replace("#EXT-X-ENDLIST", "").replace("#EXT-X-PLAYLIST-TYPE:VOD", "") : text.replace("#EXTINF", '#EXT-X-KEY:METHOD=AES-128,URI="/key"\n#EXTINF'));
    }
    const slow = path.startsWith("/slow/");
    if (slow) path = path.slice(5);
    if (pages[path]) return answer(200, { "content-type": "text/html" }, pages[path]);
    if (library[path]) return answer(200, { "content-type": "text/javascript" }, read(library[path]));
    if (path.startsWith("/go/")) return answer(302, { location: `https://media.test/${path.slice(4)}?once=1` });
    if (path === "/file") [path, type] = ["/v.mp4", "video/mp4"];
    if (path === "/raw") [path, type] = [u.searchParams.get("p"), "application/octet-stream"];
    if (path === "/play") {
      const [id, list] = u.searchParams.get("id") === "d" ? ["d", "manifest.mpd"] : [u.searchParams.get("id"), "master.m3u8"];
      let text = read(`${media}/${id}/${list}`).toString();
      // Links inside the list must not depend on its own address.
      text = id === "d" ? text.replace(/<Period/, `<BaseURL>${u.origin}/d/</BaseURL><Period`) : text.replace(/^(q\d\.m3u8)$/gm, `${u.origin}/${id}/$1`);
      return answer(200, { "content-type": id === "d" ? TYPES.mpd : TYPES.m3u8 }, text);
    }
    let body;
    try { if (path.includes("..")) throw 0; body = read(media + path); } catch { return answer(404, {}, ""); }
    const r = /bytes=(\d+)-(\d*)/.exec(q.headers.range ?? "");
    if (slow && q.headers["user-agent"]?.startsWith("Universal") && !(r && r[2] === "0")) {
      s.writeHead(200, { "content-type": type, "content-length": body.length });
      const step = Math.ceil(body.length / 30);
      for (let at = 0; at < body.length && !s.destroyed; at += step) { s.write(body.subarray(at, at + step)); await new Promise((r) => setTimeout(r, 120)); }
      return s.end();
    }
    if (!r) return answer(200, { "content-type": type ?? "application/octet-stream", "content-length": body.length, "accept-ranges": "bytes" }, body);
    const from = Number(r[1]), to = r[2] ? Math.min(Number(r[2]), body.length - 1) : body.length - 1;
    answer(206, { "content-type": type ?? "application/octet-stream", "content-range": `bytes ${from}-${to}/${body.length}`, "accept-ranges": "bytes" }, body.subarray(from, to + 1));
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  return { port: server.address().port, stop: () => { server.closeAllConnections(); server.close(); } };
}
