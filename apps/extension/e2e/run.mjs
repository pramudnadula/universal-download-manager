// Tests the built extension in a real, hidden browser with the real app.
// Needs Chrome, FFmpeg, OpenSSL and Rust. Usage: npm run test:browser [name]
import { execFileSync, spawn } from "node:child_process";
import { chmodSync, cpSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { browserPath, press, sleep, startBrowser, texts, until } from "./browser.mjs";
import { makeMedia } from "./media.mjs";
import { refused, startSite } from "./site.mjs";

const HERE = fileURLToPath(new URL(".", import.meta.url)), ROOT = join(HERE, "../../..");
const ID = "aooemjkbjabcelpecpheoplpogimnjgb", POPUP = `chrome-extension://${ID}/popup.html`;
const websites = process.argv[2] === "--websites", only = websites ? undefined : process.argv[2];
if (!browserPath) throw new Error("No browser was found. Set BROWSER to its path.");

const work = mkdtempSync(join(tmpdir(), "udm-browser-test-")), media = join(HERE, ".media");
makeMedia(media);
execFileSync("cargo", ["build", "-q", "-p", "udm-link", "--features", "test-site", "--example", "browser_test", "--bin", "udm-host"], { cwd: ROOT, stdio: "inherit" });
// The app checks certificates as always, so the website needs a proper one.
const openssl = (...args) => execFileSync("openssl", args, { cwd: work, stdio: "ignore" });
writeFileSync(join(work, "ca.cnf"), "[req]\ndistinguished_name=n\nx509_extensions=e\nprompt=no\n[n]\nCN=UDM test\n[e]\nbasicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign\nsubjectKeyIdentifier=hash\n");
writeFileSync(join(work, "site.ext"), "basicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\nsubjectAltName=DNS:site.test,DNS:media.test,DNS:player.test\n");
openssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-config", "ca.cnf", "-keyout", "ca.key", "-out", "ca.pem");
openssl("req", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=site.test", "-keyout", "key.pem", "-out", "site.csr");
openssl("x509", "-req", "-in", "site.csr", "-CA", "ca.pem", "-CAkey", "ca.key", "-set_serial", "2", "-days", "2", "-extfile", "site.ext", "-out", "cert.pem");
const site = await startSite(media, readFileSync(join(work, "key.pem")), readFileSync(join(work, "cert.pem")));

let failed = 0, passed = 0;
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
async function test(name, f) {
  if (only && !name.includes(only)) return;
  try { await f(); passed++; console.log(`ok    ${name}`); } catch (e) { failed++; console.log(`FAIL  ${name}\n      ${e.message}`); }
}
function expect(name, got, wanted) { if (!same(got, wanted)) throw new Error(`${name}\n      got    ${JSON.stringify(got)}\n      wanted ${JSON.stringify(wanted)}`); }
/** Runs a few at a time, so that the computer is not overloaded. */
async function some(list, f, count = 3) { const left = [...list]; await Promise.all(Array.from({ length: count }, async () => { for (let x; (x = left.shift());) await f(x); })); }

const quote = (s) => `'${s.replaceAll("'", `'\\''`)}'`;
/** `on` is an extension that may see every website, as after the user's yes to
 *  the browser's question. A hidden browser cannot show that question. */
async function start(on) {
  const dir = join(work, on ? "on" : "off"), profile = join(dir, "profile"), extension = join(dir, "extension"), log = join(dir, "log.jsonl"), app = join(dir, "app");
  for (const d of [join(profile, "NativeMessagingHosts"), join(app, "downloads")]) mkdirSync(d, { recursive: true });
  cpSync(join(HERE, "../dist/chrome-mv3"), extension, { recursive: true });
  // UDM_TEST_TOOLS names a folder with the real programs. Otherwise a script
  // stands for yt-dlp, and only one of the two apps has it.
  const tools = join(app, "tools");
  if (websites && process.env.UDM_TEST_TOOLS) cpSync(process.env.UDM_TEST_TOOLS, tools, { recursive: true });
  else if (on) {
    mkdirSync(tools);
    const format = (format_id, height) => ({ format_id, height, ext: "mp4", vcodec: "avc1", acodec: "mp4a", filesize: 1e5, protocol: "https" });
    writeFileSync(join(tools, "info"), JSON.stringify({ _type: "video", title: "A website film", duration: 12, live_status: "not_live", formats: [format("18", 360), format("22", 720)] }));
    writeFileSync(join(tools, "yt-dlp"), `#!/bin/sh\ncase "$*" in *--dump-single-json*) cat ${quote(join(tools, "info"))};; *--format=18*) cp ${quote(join(media, "v.mp4"))} media.mp4;; *) exit 1;; esac\n`, { mode: 0o755 });
    writeFileSync(join(tools, "deno"), "", { mode: 0o755 });
  }
  if (on) {
    const file = join(extension, "manifest.json"), m = JSON.parse(readFileSync(file));
    m.host_permissions = m.optional_host_permissions; delete m.optional_host_permissions;
    m.permissions.push("webRequest"); m.optional_permissions = m.optional_permissions.filter((p) => p !== "webRequest");
    writeFileSync(file, JSON.stringify(m));
  }
  writeFileSync(log, "");
  const program = spawn(join(ROOT, "target/debug/examples/browser_test"), [app, `127.0.0.1:${site.port}`, join(work, "ca.pem")], { stdio: ["ignore", "pipe", "inherit"] });
  await new Promise((ok, no) => { program.stdout.once("data", ok); program.once("exit", () => no(new Error("the app did not start"))); });
  const host = join(dir, "host.sh");
  writeFileSync(host, `#!/bin/sh\nexport UDM_DATA_DIR=${quote(app)} UDM_LOG=${quote(log)} UDM_HOST=${quote(join(ROOT, "target/debug/udm-host"))}\nexec ${quote(process.execPath)} ${quote(join(HERE, "host.mjs"))} "$@"\n`);
  chmodSync(host, 0o755);
  writeFileSync(join(profile, "NativeMessagingHosts/org.udm.host.json"), JSON.stringify({ name: "org.udm.host", description: "test", path: host, type: "stdio", allowed_origins: [`chrome-extension://${ID}/`] }));
  const b = await startBrowser(profile, websites ? undefined : site.port);
  const { id } = await b.cdp("Extensions.loadUnpacked", { path: extension });
  if (id !== ID) throw new Error("the extension has another id");
  const popup = await b.open(POPUP);
  await until(() => popup.run(`document.getElementById("state").textContent.startsWith("Approve")`));
  await sleep(400);
  if (on) {
    await popup.run(`chrome.storage.local.set({ button: true })`);
    if (!await until(() => popup.run(`chrome.scripting.getRegisteredContentScripts().then((r) => r.length === 1)`))) throw new Error("the button could not be turned on");
  }
  return { ...b, popup, downloads: join(app, "downloads"), messages: () => readFileSync(log, "utf8").trim().split("\n").filter(Boolean).map((l) => JSON.parse(l)), stop: async () => { await b.stop(); program.kill(); } };
}

// What each player must offer, in page order. "sure" is false if the page gives
// no way to tell which stream belongs to which player.
const A = "hls /a/master.m3u8", B = "hls /b/master.m3u8", D = "dash /d/manifest.mpd", V = "file /v.mp4";
const CASES = [
  ["/direct", [[V]]], ["/direct-no-ending", [["file /file?id=1"]]], ["/direct-redirect", [["file /go/v.mp4"]]],
  ["/formats", [["file /v.webm", V]]],
  ["/hls", [[A]]], ["/hls-no-ending", [["hls /play?id=a"]]], ["/hls-single", [["hls /a/q0.m3u8"]]], ["/hls-quality", [[A]], { stay: 3000 }],
  ["/dash", [[D]]], ["/dash-no-ending", [["dash /play?id=d"]]],
  ["/several", [[V], [D], [A]]],
  ["/two-unclear", [[A, B], [A, B]], { sure: false }], ["/two-named", [[A], [B]]],
  ["/second-later", [[A], [B]]], ["/next-preloaded", [[A]], { stay: 4000 }],
  ["/late", [[A]]], ["/replaced", [[B]], { done: true, before: [A] }], ["/removed", [], { done: true, before: [A] }],
  ["/watch/1", [[B]], { done: true, before: [A] }], ["/show/1", [[]], { done: true, before: [A] }], ["/advert", [[A]], { done: true }],
  ["/shadow", [[A]]], ["/shadow-closed", [[A]]], ["/outer", [[A]], { frame: "player.test" }],
  ["/drm", [[]]], ["/drm-beside", [[], [V]]],
  ["/expired", [[]]], ["/renewed", [["hls /a/master.m3u8?Expires=4000000600&Signature=2"]], { done: true, before: ["hls /a/master.m3u8?Expires=4000000000&Signature=1"] }],
  ["/pieces", [[]]], ["/pieces-unnamed", [[]]], ["/whole", [[V]]], ["/worker", [["hls /play?id=a"]]],
  ["/camera", [[]]], ["/known-media", [[], []]], ["/small", [[V]], { buttons: 0 }], ["/text", []],
  // Found, but the app cannot save it, so there is no button.
  ["/locked", [["hls /locked/q0.m3u8"]], { buttons: 0, before: [V] }], ["/broadcast", [["hls /live/q0.m3u8"]], { buttons: 0, before: [V] }],
  ["/compact", [[V]]], ["/corner", [[V]]], ["/dialog", [[V]]],
];
const BIG = "Download this video", isButton = (t) => t === BIG || t === "\u2193";
const VIEWS = `JSON.stringify([...udmMedia.players.values()].map((p) => ({ sure: p.view.sure, offers: p.view.offers.map((o) => { const u = new URL(o.url); return o.kind + " " + u.pathname + u.search; }) })))`;

async function detection(b) {
  await some(CASES, ([path, wanted, o = {}]) => test(`detects ${path}`, async () => {
    const page = await b.open(`https://site.test${path}`);
    let at = page;
    try {
      if (o.frame) {
        const t = await until(async () => (await b.targets((t) => t.type === "iframe" && t.url.includes(o.frame)))[0]);
        at = await b.attach(t.targetId);
      }
      const ever = new Set(), look = async () => { const v = JSON.parse(await at.inside(VIEWS, ID)); for (const x of v) for (const y of x.offers) ever.add(y); return v; };
      let now = [];
      const right = async () => { now = await look(); return same(now.map((x) => x.offers), wanted); };
      if (o.done) await until(async () => { await look(); return (await page.run("document.title")) === "done"; }, 20_000);
      if (!wanted.flat().length) await until(() => at.run(`[...document.querySelectorAll("video")].every((v) => v.currentTime > 0)`), 4000);
      await until(right, 12_000);
      // It must stay right, also after pieces and other lists were loaded.
      const end = Date.now() + (o.stay ?? 2200);
      let wrong; while (Date.now() < end) { if (!(await right())) wrong = now; await sleep(100); }
      expect("offers", (wrong ?? now).map((x) => x.offers), wanted);
      expect("certainty", now.every((x) => x.sure), o.sure ?? true);
      const extra = [...ever].filter((x) => !wanted.flat().includes(x) && !o.before?.includes(x));
      expect("never offered anything else", extra, []);
      const buttons = o.buttons ?? wanted.filter((w) => w.length).length;
      const count = async () => (await texts(at)).filter((t) => isButton(t.text)).length;
      await until(async () => (await count()) === buttons, 3000);
      if (await count() !== buttons) console.log(`      the app said ${await at.inside(`JSON.stringify([...udmMedia.players.values()].flatMap((p) => p.view.offers).map((o) => udmAnswers.get(o) ?? null)).slice(0, 600)`, ID)}`);
      expect("buttons", await count(), buttons);
    } finally { await page.close(); }
  }));
}

const sent = (b, type = "propose") => b.messages().filter((x) => x.m.type === type);
const says = async (page, text) => { const t = (await texts(page)).map((t) => t.text); return typeof text === "string" ? t.includes(text) : t.some((x) => text.test(x)); };
async function must(what, f, ms) { const v = await until(f, ms); if (!v) throw new Error(`never: ${what}`); return v; }
const ready = (page) => must("the button", () => says(page, BIG), 12_000);
async function openPanel(page) {
  await ready(page); await press(page, BIG);
  if (!await until(() => says(page, "Size"), 5000)) throw new Error(`no table: ${JSON.stringify((await texts(page)).map((t) => t.text))}`);
}
/** Presses the Download button of the row with this quality. */
async function choose(page, quality) {
  const cells = (await texts(page)).filter((t) => /^(\d+p\d*|Original|Sound only.*)$/.test(t.text)).map((t) => t.text);
  if (!cells.includes(quality)) throw new Error(`${quality} is missing: ${JSON.stringify(cells)}`);
  await press(page, "Download", cells.indexOf(quality));
}
/** What FFmpeg finds in a saved file. */
function check(b, name, wanted) {
  const all = readdirSync(b.downloads);
  if (!all.includes(name)) throw new Error(`${name} was not saved, only ${JSON.stringify(all)}`);
  const file = join(b.downloads, name);
  const p = JSON.parse(execFileSync("ffprobe", ["-v", "error", "-show_entries", "stream=codec_type,height:format=duration", "-of", "json", file]));
  const of = (kind) => p.streams.find((s) => s.codec_type === kind);
  expect(name, [of("video")?.height ?? null, !!of("audio"), Math.round(Number(p.format.duration))], wanted);
  execFileSync("ffmpeg", ["-v", "error", "-xerror", "-i", file, "-f", "null", "-"]);
}
const picture = async (page, name) => { if (process.env.PICTURES) writeFileSync(join(process.env.PICTURES, `${name}.png`), Buffer.from((await page.send("Page.captureScreenshot", {})).data, "base64")); };

async function button(b) {
  await test("from the button to a finished file: HLS", async () => {
    const page = await b.open("https://site.test/film");
    await ready(page);
    expect("nothing is added before a click", [sent(b).length, readdirSync(b.downloads)], [0, []]);
    expect("what the app was asked", sent(b, "options").every(({ m }) => !("title" in m.candidate)), true);
    await openPanel(page);
    const shown = (await texts(page)).map((t) => t.text);
    for (const t of ["A film", "site.test", "Format", "Quality", "360p", "180p", "TS"]) if (!shown.includes(t)) throw new Error(`${t} is missing: ${JSON.stringify(shown)}`);
    await picture(page, "panel");
    await choose(page, "180p");
    await must("saved", () => says(page, "Saved"), 20_000);
    const { m } = sent(b).at(-1);
    expect("message", [m.candidate.url, m.candidate.kind, m.candidate.pageOrigin, m.candidate.title], ["https://site.test/play?id=a&n=film", "hls", "https://site.test", "A film"]);
    check(b, "A film.ts", [180, true, 12]);
    await choose(page, "360p");
    await must("the second file", () => readdirSync(b.downloads).includes("A film (1).ts"), 20_000);
    check(b, "A film (1).ts", [360, true, 12]);
    await page.close();
  });
  await test("from the button to a finished file: DASH, joined by FFmpeg", async () => {
    const page = await b.open("https://site.test/film-dash");
    await openPanel(page); await choose(page, "360p");
    await must("saved", () => says(page, "Saved"), 20_000);
    check(b, "Another film.mp4", [360, true, 12]);
    await choose(page, "Sound only");
    await must("the sound", () => readdirSync(b.downloads).includes("Another film.m4a"), 20_000);
    check(b, "Another film.m4a", [null, true, 12]);
    await page.close();
  });
  await test("shows progress while a file is saved", async () => {
    const page = await b.open("https://site.test/slow-file");
    await openPanel(page); await choose(page, "Original");
    await must("a percentage with speed", () => says(page, /^\d+% \u00b7 .+\/s$/), 8000);
    await must("the percentage on the button", () => says(page, /^\d+%$/), 3000);
    await picture(page, "progress");
    await must("saved", () => says(page, "Saved"), 20_000);
    check(b, "A slow film.mp4", [360, true, 12]);
    await page.close();
  });
  await test("a duplicate is added only after a second yes", async () => {
    const page = await b.open("https://site.test/titled");
    await openPanel(page); await choose(page, "Original");
    await must("saved", () => says(page, "Saved"), 15_000);
    expect("the video's own title", sent(b).at(-1).m.candidate.title, "Summer by the sea");
    await press(page, "Saved"); await press(page, "Saved"); await choose(page, "Original");
    await must("the question", () => says(page, "Download again"));
    expect("the answer", [sent(b).at(-1).r.type, sent(b).at(-1).r.name], ["duplicate", "Summer by the sea.mp4"]);
    await press(page, "Download again");
    await must("the second file", () => readdirSync(b.downloads).includes("Summer by the sea (1).mp4"), 15_000);
    await page.close();
  });
  await test("an expired link continues with the page's newer one", async () => {
    const page = await b.open("https://site.test/guarded");
    await openPanel(page);
    refused.add("1");
    await choose(page, "Original");
    await must("the failure", () => says(page, /refused access/), 10_000);
    await page.run(`document.querySelector("video").src = "/v.mp4?Expires=4000000600&Signature=2&n=guard"`);
    await must("the file", () => readdirSync(b.downloads).includes("A guarded film.mp4"), 15_000);
    expect("renewed", sent(b, "renew").map((x) => [x.m.url, x.r.used]), [["https://site.test/v.mp4?Expires=4000000600&Signature=2&n=guard", true]]);
    check(b, "A guarded film.mp4", [360, true, 12]);
    await page.close();
  });
  await test("a page cannot press the button", async () => {
    const page = await b.open("https://site.test/direct"), before = sent(b).length;
    await ready(page);
    await page.run(`[...document.documentElement.children].pop().click()`);
    await sleep(400);
    expect("messages", sent(b).length, before);
    expect("texts", (await texts(page)).map((t) => t.text), [BIG, "\u00d7"]);
    await press(page, "\u00d7");
    expect("hidden by the user", await until(async () => !(await texts(page)).length, 3000), true);
    await page.close();
  });
  // The browser allows fullscreen in a tab, but not in the small windows used above.
  const fullscreen = async (path) => {
    const page = await b.attach((await b.cdp("Target.createTarget", { url: `https://site.test/${path}` })).targetId);
    await ready(page);
    const click = async (x, y) => { for (const type of ["mousePressed", "mouseReleased"]) await page.send("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 }); };
    await click(100, 180);
    await must("fullscreen", () => page.run("!!document.fullscreenElement"), 3000);
    return { page, click };
  };
  for (const [path, what, name] of [["film-full", "a fullscreen player", "full"], ["film-full-part", "a fullscreen player inside a component", "part"]]) await test(`works in ${what}`, async () => {
    const { page } = await fullscreen(path);
    await must("the button in front", async () => { await page.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 300 + Math.random() * 9, y: 300 }); return page.run(`document.elementFromPoint(innerWidth - 60, 24)?.nodeName === "DIV"`); }, 5000);
    await openPanel(page); await picture(page, path); await choose(page, "180p");
    await must("saved", () => says(page, "Saved"), 20_000);
    expect("the stream", sent(b).at(-1).m.candidate.url, `https://site.test/b/master.m3u8?n=${name}`);
    expect("still fullscreen", await page.run("!!document.fullscreenElement"), true);
    await page.run("document.exitFullscreen()");
    await must("the normal place", () => page.run(`!document.fullscreenElement && [...document.documentElement.children].some((e) => e.matches(":popover-open"))`), 3000);
    await page.close();
  });
  await test("shows no dead button on a bare fullscreen video", async () => {
    const { page, click } = await fullscreen("film-full-bare");
    const shown = () => page.run(`[...document.documentElement.children].some((e) => e.popover === "manual" && e.getBoundingClientRect().width > 0)`);
    expect("hidden", await until(async () => !(await shown()), 3000), true);
    await click(450, 300);
    expect("back after fullscreen", await until(async () => !(await page.run("!!document.fullscreenElement")) && await shown(), 4000), true);
    await openPanel(page);
    await page.close();
  });
  await test("the panel opens in its final place", async () => {
    const page = await b.open("https://site.test/direct");
    await ready(page);
    const edges = `(() => { const r = [...document.documentElement.children].pop().getBoundingClientRect(); return [r.left, r.right, r.top].map(Math.round); })()`;
    // The message arrives before the browser draws the next picture.
    await page.run(`addEventListener("click", () => { const c = new MessageChannel(); c.port1.onmessage = () => { window.first = ${edges}; }; c.port2.postMessage(0); }, true)`);
    await openPanel(page); await sleep(300);
    expect("first and final place", await page.run("window.first"), await page.run(edges));
    await page.close();
  });
  await test("keeps the player's own controls free", async () => {
    const page = await b.open("https://site.test/corner");
    await ready(page); await sleep(400); await picture(page, "corner");
    for (const type of ["mousePressed", "mouseReleased"]) await page.send("Input.dispatchMouseEvent", { type, x: 360, y: 20, button: "left", clickCount: 1 });
    expect("the page's button still works", await until(() => page.run(`document.title === "cast"`), 2000), true);
    await openPanel(page);
    await page.close();
  });
  await test("a small player gets a small button and a full table", async () => {
    const page = await b.open("https://site.test/compact");
    await must("the small button", () => says(page, "\u2193"), 12_000);
    await press(page, "\u2193"); await must("the table", () => says(page, "Size")); await picture(page, "compact");
    const before = sent(b).length;
    await choose(page, "Original"); await must("a message", () => sent(b).length > before);
    await page.close();
  });
  await test("works inside a dialog", async () => {
    const page = await b.open("https://site.test/dialog");
    await openPanel(page);
    await page.close();
  });
  await test("the choice survives a stopped background script", async () => {
    const page = await b.open("https://site.test/film-b");
    await openPanel(page);
    for (const t of await b.targets((t) => t.type === "service_worker" && t.url.includes(ID))) await b.cdp("Target.closeTarget", { targetId: t.targetId });
    await until(async () => !(await b.targets((t) => t.type === "service_worker" && t.url.includes(ID))).length, 3000);
    const before = sent(b).length;
    await choose(page, "360p");
    await must("a message", () => sent(b).length > before);
    expect("kind", sent(b).at(-1).m.candidate.kind, "hls");
    await page.close();
  });
  await test("stays light on a large, changing page", async () => {
    const page = await b.open("https://site.test/large");
    await until(async () => (await texts(page)).length);
    const ms = await page.inside(`(async () => { let n = 0, sum = 0; const real = udmMedia.update.bind(udmMedia); udmMedia.update = (...a) => { const t = performance.now(); real(...a); sum += performance.now() - t; n++; };
      await new Promise((r) => setTimeout(r, 4000)); delete udmMedia.update; return [n, sum / 4000]; })()`, ID);
    console.log(`      ${ms[0]} checks in 4 s used ${(ms[1] * 100).toFixed(1)}% of the time`);
    if (ms[1] > 0.05) throw new Error("more than 5% of the time");
    await page.close();
  });
  await test("no script on known websites", async () => {
    const page = await b.open("https://www.dailymotion.com/hls"); await sleep(1500);
    expect("texts", (await texts(page)).length, 0);
    expect("script", await page.inside("1", ID).catch(() => "none"), "none");
    await page.close();
  });
  // The button of known websites. `asked` counts the questions about a video.
  const asked = () => sent(b, "options").length + sent(b, "describe").length;
  await test("YouTube: from the button to a finished file", async () => {
    const before = asked(), page = await b.open("https://www.youtube.com/shorts/ScMzIvxBSi4?feature=x");
    await ready(page); await sleep(1500);
    expect("questions before a click", asked(), before);
    await openPanel(page); await picture(page, "youtube-button");
    expect("the page's title", await says(page, "A short film"), true);
    await choose(page, "360p");
    await must("saved", () => says(page, "Saved"), 20_000);
    const { candidate } = sent(b).at(-1).m;
    expect("sent", [candidate.url, candidate.kind], ["https://www.youtube.com/watch?v=ScMzIvxBSi4", "site"]);
    check(b, "A website film.mp4", [360, true, 12]);
    await page.run(`leave("/")`);
    await page.run(`document.body.append("changed")`);
    await must("no button on a page that names no video", async () => !(await page.run(`[...document.documentElement.children].some((e) => e.popover === "manual" && e.style.display !== "none")`)));
    await page.close();
  });
  await test("YouTube: no button with DRM or without a video page", async () => {
    for (const path of ["embed/drmdrmdrm00", "hls"]) {
      const page = await b.open(`https://www.youtube.com/${path}`);
      await must("the player", () => page.run(`document.querySelector("video")?.currentTime > 0`)); await sleep(1500);
      expect(path, (await texts(page)).length, 0);
      await page.close();
    }
  });
  await test("YouTube inside another website", async () => {
    const page = await b.open("https://site.test/embeds");
    const t = await must("the frame", async () => (await b.targets((t) => t.type === "iframe" && t.url.includes("/embed/")))[0]), frame = await b.attach(t.targetId);
    await ready(frame);
    await page.close();
  });
  await test("Facebook: a button only on posts that name one video", async () => {
    const page = await b.open("https://www.facebook.com/feed");
    await page.run(`document.querySelectorAll("video").forEach((v) => { v.style.height = "180px"; })`);
    await ready(page); await sleep(1500);
    expect("buttons", (await texts(page)).filter((t) => isButton(t.text)).length, 1);
    await openPanel(page);
    expect("asked about", sent(b, "options").at(-1).m.candidate.url, "https://www.facebook.com/watch/?v=111");
    await page.close();
  });
  await test("turning it off removes everything", async () => {
    const page = await b.open("https://site.test/direct");
    await until(async () => (await texts(page)).length);
    await b.popup.run(`chrome.storage.local.set({ button: false })`);
    await until(() => b.popup.run(`chrome.scripting.getRegisteredContentScripts().then((r) => r.length === 0)`));
    await until(async () => !(await texts(page)).length, 3000);
    expect("texts", (await texts(page)).length, 0);
    const kept = () => b.popup.run(`chrome.storage.session.get().then((s) => Object.keys(s).filter((k) => k.startsWith("media.")))`);
    await until(async () => !(await kept()).length, 3000);
    expect("kept media", await kept(), []);
    await page.close();
  });
}

/** Opens the extension's window on a page, as a click on its icon does. */
async function popupOn(b, url) {
  const page = await b.open(`https://${url}`);
  await until(() => page.run(`[...document.querySelectorAll("video")].every((v) => v.currentTime > 0) && document.readyState === "complete"`), 5000);
  await sleep(1500);
  await b.cdp("Target.activateTarget", { targetId: page.targetId });
  const [tab] = await b.targets((t) => t.type === "tab" && t.url === `https://${url}`);
  await b.cdp("Extensions.triggerAction", { id: ID, targetId: tab.targetId });
  const t = await must("the popup", async () => (await b.targets((t) => t.url === POPUP && t.type !== "tab" && t.targetId !== b.popup.targetId))[0]);
  const p = await b.attach(t.targetId);
  await until(() => p.run(`document.getElementById("state").textContent.startsWith("Connected")`));
  await p.run(`document.getElementById("find").click()`);
  await until(() => p.run(`!document.getElementById("find").disabled && !document.getElementById("panel").hidden`), 20_000);
  return { page, p };
}
async function popupDownload(b) {
  await test("from the extension's window to a finished file", async () => {
    const { page, p } = await popupOn(b, "site.test/film-popup");
    await must("the table", () => p.run(`document.querySelectorAll("#links tbody tr").length === 2`));
    await picture(p, "popup");
    await p.run(`[...document.querySelectorAll("#links tbody tr")].find((r) => r.textContent.includes("180p")).querySelector("button").click()`);
    await must("saved", () => p.run(`document.getElementById("jobs").textContent.includes("Saved")`), 20_000);
    check(b, "A film for the window.ts", [180, true, 12]);
    await p.close(); await page.close();
  });
}
async function websiteDownload(b) {
  await test("from a website's page to a finished file", async () => {
    const { page, p } = await popupOn(b, "www.youtube.com/watch?v=aqz-KE-bpKQ");
    await must("the table", () => p.run(`document.querySelectorAll("#links tbody tr").length === 2`));
    await picture(p, "website");
    await p.run(`[...document.querySelectorAll("#links tbody tr")].find((r) => r.textContent.includes("360p")).querySelector("button").click()`);
    await must("saved", () => p.run(`document.getElementById("jobs").textContent.includes("Saved")`), 20_000);
    check(b, "A website film (1).mp4", [360, true, 12]);
    await p.close(); await page.close();
  });
}
async function popups(b, where) {
  const LIST = [
    ["site.test/direct", "Media found", ["v.mp4"]], ["site.test/hls", "Media found", ["master.m3u8"]], ["site.test/dash", "Media found", ["manifest.mpd"]],
    ["site.test/formats", "Media found", ["v.webm", "v.mp4"]], ["site.test/two-unclear", "cannot tell which stream", ["master.m3u8", "master.m3u8"]],
    ["site.test/drm", "Protected by DRM", []], ["site.test/pieces", "in pieces", []], ["site.test/text", "No download found", []],
    ["site.test/known-media", "X: download not allowed", []], ["site.test/blog", "A Vimeo player is inside this page.", []],
    ["www.youtube.com/watch", "YouTube: open one video", []],
    ["www.youtube.com/watch?v=aqz-KE-bpKQ", where === "on" ? "YouTube: ready to save" : "YouTube: website downloads are off", []], ["www.dailymotion.com/framed", "A Dailymotion player is inside this page.", []], ["www.dailymotion.com/consent", "Dailymotion: no video found here", []], ["www.youtube.com/hls", "Found on this page", []], ["www.youtube.com/drm", "Not possible. The video is protected by DRM.", []], ["www.netflix.com/watch", "Protected by DRM", []],
    ["site.test/outer", where === "on" ? "Media found" : "another site", where === "on" ? ["master.m3u8"] : []],
  ];
  for (const [url, state, names] of LIST) await test(`popup (${where}) ${url}`, async () => {
    const { page, p } = await popupOn(b, url);
    try {
      const text = await p.run(`document.getElementById("panel").innerText + document.getElementById("note").textContent`);
      const found = await p.run(`[...document.querySelectorAll("#links li > span")].map((s) => s.textContent)`);
      await p.close();
      if (!text.includes(state)) throw new Error(`said ${JSON.stringify(text)}`);
      expect("links", found.sort(), [...names].sort());
    } finally { await page.close(); }
  });
}

/** Opens one public page of each real website, without an account, and prints
 *  what the extension says. Pages change, so people read the result. Vimeo, X
 *  and Reddit turn away hidden browsers, so look at those yourself. */
async function realWebsites() {
  const PAGES = process.argv.length > 3 ? process.argv.slice(3) : ["https://www.youtube.com/watch?v=aqz-KE-bpKQ", "https://www.youtube.com/",
    "https://www.dailymotion.com/video/x84sh87", "https://www.facebook.com/watch/?v=10153231379946729", "https://www.instagram.com/p/fA9uwTtkSN/",
    "https://www.tiktok.com/@scout2015/video/6718335390845095173", "https://www.twitch.tv/twitch", "https://www.netflix.com/title/80057281"];
  const b = await start(!!process.env.UDM_TEST_TOOLS), pages = await Promise.all(PAGES.map((u) => b.open(u)));
  await until(async () => (await Promise.all(pages.map((p) => p.run(`[...document.querySelectorAll("video")].some((v) => v.readyState > 1)`).catch(() => false)))).every(Boolean), 20_000);
  for (const [i, page] of pages.entries()) {
    console.log(`\n${PAGES[i]}`);
    try {
      await b.cdp("Target.activateTarget", { targetId: page.targetId });
      if (process.env.UDM_TEST_TOOLS) {
        const there = await until(() => says(page, BIG), 8000);
        await picture(page, `real-${i}-button`);
        console.log(`  button on the video: ${there ? "yes" : "no"}`);
        if (there) {
          await press(page, BIG);
          const ok = await until(() => says(page, "Size"), 60_000);
          await picture(page, `real-${i}-panel`);
          console.log(`  its panel: ${ok ? (await texts(page)).map((t) => t.text).filter((t) => /^(\d+p\d*|HD|SD)$/.test(t)).join(", ") : JSON.stringify((await texts(page)).map((t) => t.text))}`);
        }
      }
      const url = await page.run("location.href"), [tab] = await b.targets((t) => t.type === "tab" && t.url === url);
      if (url !== PAGES[i]) console.log(`  now at ${url}`);
      await b.cdp("Extensions.triggerAction", { id: ID, targetId: tab.targetId });
      const t = await must("the popup", async () => (await b.targets((t) => t.url === POPUP && t.type !== "tab" && t.targetId !== b.popup.targetId))[0]), p = await b.attach(t.targetId);
      await until(() => p.run(`document.getElementById("state").textContent.startsWith("Connected")`));
      await p.run(`document.getElementById("find").click()`);
      await until(() => p.run(`!document.getElementById("find").disabled && !document.getElementById("panel").hidden`), 20_000);
      console.log((await p.run(`document.getElementById("panel").innerText`)).replace(/^/gm, "  "));
      console.log(`  (players: ${await page.run(`JSON.stringify([...document.querySelectorAll("video")].map((v) => { const r = v.getBoundingClientRect(); return [Math.round(r.width), Math.round(r.height), v.currentSrc.slice(0, 30), v.readyState, v.mediaKeys !== null]; }))`)})`);
      if (process.env.UDM_TEST_TOOLS && await p.run(`document.querySelectorAll("#links li").length > 0`)) {
        await must("the table", () => p.run(`document.querySelectorAll("#links tbody tr").length > 0`), 60_000);
        console.log((await p.run(`[...document.querySelectorAll("#links tbody tr")].map((r) => [...r.cells].slice(0, 3).map((c) => c.innerText.replace("\\n", " ")).join(" | ")).join("\\n")`)).replace(/^/gm, "  "));
        await picture(p, `real-${i}-table`);
        // The smallest video is the last one before the sound.
        await p.run(`[...document.querySelectorAll("#links tbody tr")].filter((r) => !r.textContent.includes("Sound only")).at(-1).querySelector("button").click()`);
        await must("saved", () => p.run(`document.getElementById("jobs").textContent.includes("Saved")`), 120_000);
        const name = await p.run(`document.querySelector("#jobs strong").textContent`);
        console.log(`  saved ${name}: ${execFileSync("ffprobe", ["-v", "error", "-show_entries", "stream=codec_name,height:format=duration", "-of", "csv=p=0", join(b.downloads, name)]).toString().trim().replaceAll("\n", " ")}`);
      }
      await picture(page, `real-${i}`); await picture(p, `real-${i}-popup`);
      await p.close();
    } catch (e) { console.log(`  could not be checked: ${e.message}`); }
  }
  await b.stop(); site.stop(); process.exit(0);
}
if (websites) await realWebsites();

const [on, off] = await Promise.all([start(true), start(false)]);
try {
  await Promise.all([
    (async () => { await detection(on); await popups(on, "on"); await button(on); await websiteDownload(on); })(),
    (async () => {
      await test("asks for no website access at first", async () => {
        const p = await off.popup.run(`chrome.permissions.getAll()`);
        expect("permissions", [p.origins, p.permissions.sort()], [[], ["activeTab", "contextMenus", "nativeMessaging", "scripting", "storage"]]);
      });
      await popups(off, "off");
      await popupDownload(off);
    })(),
  ]);
} finally {
  await Promise.all([on.stop(), off.stop()]); site.stop();
}
console.log(`\n${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
