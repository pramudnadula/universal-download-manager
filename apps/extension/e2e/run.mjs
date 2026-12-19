// Tests the built extension in a real, hidden browser with the real app.
// Needs Chrome, FFmpeg, OpenSSL and Rust. Usage: npm run test:browser [name]
import { execFileSync, spawn } from "node:child_process";
import { chmodSync, cpSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { browserPath, press, sleep, startBrowser, texts, until } from "./browser.mjs";
import { makeMedia } from "./media.mjs";
import { startSite } from "./site.mjs";

const HERE = fileURLToPath(new URL(".", import.meta.url)), ROOT = join(HERE, "../../..");
const ID = "aooemjkbjabcelpecpheoplpogimnjgb", POPUP = `chrome-extension://${ID}/popup.html`;
const only = process.argv[2];
if (!browserPath) throw new Error("No browser was found. Set BROWSER to its path.");

const work = mkdtempSync(join(tmpdir(), "udm-browser-test-")), media = join(HERE, ".media");
makeMedia(media);
execFileSync("cargo", ["build", "-q", "-p", "udm-link", "--example", "browser_test", "--bin", "udm-host"], { cwd: ROOT, stdio: "inherit" });
execFileSync("openssl", ["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-subj", "/CN=site.test", "-keyout", "key.pem", "-out", "cert.pem"], { cwd: work, stdio: "ignore" });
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

/** `on` is an extension that may see every website, as after the user's yes to
 *  the browser's question. A hidden browser cannot show that question. */
async function start(on) {
  const dir = join(work, on ? "on" : "off"), profile = join(dir, "profile"), extension = join(dir, "extension"), log = join(dir, "log.jsonl"), app = join(dir, "app");
  for (const d of [join(profile, "NativeMessagingHosts"), join(app, "downloads")]) mkdirSync(d, { recursive: true });
  cpSync(join(HERE, "../dist/chrome-mv3"), extension, { recursive: true });
  if (on) {
    const file = join(extension, "manifest.json"), m = JSON.parse(readFileSync(file));
    m.host_permissions = m.optional_host_permissions; delete m.optional_host_permissions;
    m.permissions.push("webRequest"); m.optional_permissions = m.optional_permissions.filter((p) => p !== "webRequest");
    writeFileSync(file, JSON.stringify(m));
  }
  writeFileSync(log, "");
  const program = spawn(join(ROOT, "target/debug/examples/browser_test"), [app], { stdio: ["ignore", "pipe", "inherit"] });
  await new Promise((ok, no) => { program.stdout.once("data", ok); program.once("exit", () => no(new Error("the app did not start"))); });
  const host = join(dir, "host.sh"), quote = (s) => `'${s.replaceAll("'", `'\\''`)}'`;
  writeFileSync(host, `#!/bin/sh\nexport UDM_DATA_DIR=${quote(app)} UDM_LOG=${quote(log)} UDM_HOST=${quote(join(ROOT, "target/debug/udm-host"))}\nexec ${quote(process.execPath)} ${quote(join(HERE, "host.mjs"))} "$@"\n`);
  chmodSync(host, 0o755);
  writeFileSync(join(profile, "NativeMessagingHosts/org.udm.host.json"), JSON.stringify({ name: "org.udm.host", description: "test", path: host, type: "stdio", allowed_origins: [`chrome-extension://${ID}/`] }));
  const b = await startBrowser(profile, site.port);
  const { id } = await b.cdp("Extensions.loadUnpacked", { path: extension });
  if (id !== ID) throw new Error("the extension has another id");
  const popup = await b.open(POPUP);
  await until(() => popup.run(`document.getElementById("state").textContent.startsWith("Approve")`));
  await sleep(400);
  if (on) {
    await popup.run(`chrome.storage.local.set({ button: true })`);
    if (!await until(() => popup.run(`chrome.scripting.getRegisteredContentScripts().then((r) => r.length === 1)`))) throw new Error("the button could not be turned on");
  }
  return { ...b, popup, messages: () => readFileSync(log, "utf8").trim().split("\n").filter(Boolean).map((l) => JSON.parse(l)), stop: async () => { await b.stop(); program.kill(); } };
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
];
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
      const count = async () => (await texts(at)).filter((t) => t.text === "Download").length;
      await until(async () => (await count()) === buttons, 3000);
      expect("buttons", await count(), buttons);
    } finally { await page.close(); }
  }));
}

const links = (b) => b.messages().filter((x) => ["propose", "options", "renew"].includes(x.m.type));
async function button(b) {
  await test("button sends the chosen option and the title to the app", async () => {
    const page = await b.open("https://site.test/hls-no-ending"), before = links(b).length;
    await until(async () => (await texts(page)).length);
    expect("nothing is sent before a click", links(b).length, before);
    await press(page, "Download");
    await until(async () => (await texts(page)).filter((t) => t.text === "Download").length === 2);
    await press(page, "Download", 1);
    const low = "180p \u00b7 MP4 \u00b7 H.264 \u00b7 800 kB";
    if (!await until(async () => (await texts(page)).some((t) => t.text === low))) throw new Error(`no options: ${JSON.stringify((await texts(page)).map((t) => t.text))}`);
    const shown = (await texts(page)).map((t) => t.text);
    for (const t of ["360p \u00b7 MP4 \u00b7 H.264 \u00b7 about 2.0 MB", "Sound only \u00b7 French \u00b7 M4A"]) if (!shown.includes(t)) throw new Error(`${t} is missing: ${JSON.stringify(shown)}`);
    await press(page, low);
    await until(async () => (await texts(page)).some((t) => t.text === "Added to the app."));
    const { m } = links(b).at(-1);
    expect("message", [m.type, m.candidate.url, m.candidate.kind, m.candidate.pageOrigin, m.candidate.title, m.pick], ["propose", "https://site.test/play?id=a", "hls", "https://site.test", "A film", { video: "v1", sound: "s-en" }]);
    // The same choice again is a question, not a second download.
    await press(page, "Sound only \u00b7 French \u00b7 M4A");
    await until(() => links(b).at(-1).m.pick?.sound === "s-fr");
    expect("only the sound", links(b).at(-1).m.pick, { sound: "s-fr" });
    await page.close();
  });
  await test("a duplicate is added only after a second yes", async () => {
    const page = await b.open("https://site.test/titled");
    await until(async () => (await texts(page)).length);
    const send = async () => { await press(page, "Download", 1); await until(() => links(b).at(-1).m.candidate.url.endsWith("/v.mp4")); };
    await press(page, "Download"); await until(async () => (await texts(page)).filter((t) => t.text === "Download").length === 2);
    await send(); await until(async () => (await texts(page)).some((t) => t.text === "Added to the app."));
    expect("the video's own title", links(b).at(-1).m.candidate.title, "Summer by the sea");
    await press(page, "Download"); await press(page, "Download"); await sleep(200);
    await press(page, "Download", 1);
    if (!await until(async () => (await texts(page)).some((t) => t.text === "Download again"))) throw new Error(JSON.stringify((await texts(page)).map((t) => t.text)));
    expect("the second message", links(b).at(-1).r.type !== "accepted" && !links(b).at(-1).m.again, true);
    await press(page, "Download again");
    await until(() => links(b).at(-1).m.again === true);
    expect("the user's yes", links(b).at(-1).m.again, true);
    await page.close();
  });
  await test("a newer link to a sent video goes to the app by itself", async () => {
    const page = await b.open("https://site.test/renewed-later");
    await until(async () => (await texts(page)).length);
    await press(page, "Download"); await until(async () => (await texts(page)).filter((t) => t.text === "Download").length === 2);
    await press(page, "Download", 1); await until(async () => (await texts(page)).some((t) => t.text.startsWith("360p")));
    await press(page, (await texts(page)).find((t) => t.text.startsWith("360p")).text);
    await until(async () => (await texts(page)).some((t) => t.text === "Added to the app."));
    await page.run(`fetch("/b/master.m3u8?Expires=4000000600&Signature=2"); fetch("/a/master.m3u8?Expires=4000000600&Signature=2")`);
    const renewed = () => links(b).filter((x) => x.m.type === "renew").map((x) => x.m.url);
    await until(() => renewed().length, 5000); await sleep(500);
    expect("only the link of that video", renewed(), ["https://site.test/a/master.m3u8?Expires=4000000600&Signature=2"]);
    await page.close();
  });
  await test("a page cannot press the button", async () => {
    const page = await b.open("https://site.test/direct"), before = links(b).length;
    await until(async () => (await texts(page)).length);
    await page.run(`[...document.documentElement.children].pop().click()`);
    await sleep(400);
    expect("messages", links(b).length, before);
    expect("texts", (await texts(page)).map((t) => t.text), ["Download", "\u00d7"]);
    await press(page, "\u00d7"); await sleep(300);
    expect("hidden by the user", (await texts(page)).length, 0);
    await page.close();
  });
  await test("fullscreen keeps one answer", async () => {
    // The browser allows fullscreen in a tab, but not in the small windows used above.
    const page = await b.attach((await b.cdp("Target.createTarget", { url: "https://site.test/fullscreen" })).targetId);
    await until(async () => (await texts(page)).length);
    for (const type of ["mousePressed", "mouseReleased"]) await page.send("Input.dispatchMouseEvent", { type, x: 100, y: 180, button: "left", clickCount: 1 });
    expect("fullscreen", await until(() => page.run("!!document.fullscreenElement"), 3000), true);
    await sleep(1500);
    expect("offers", JSON.parse(await page.inside(VIEWS, ID)).map((x) => x.offers), [[A]]);
    await page.close();
  });
  await test("a detached page list survives a stopped background script", async () => {
    const page = await b.open("https://site.test/hls-no-ending");
    await until(async () => (await texts(page)).length);
    for (const t of await b.targets((t) => t.type === "service_worker" && t.url.includes(ID))) await b.cdp("Target.closeTarget", { targetId: t.targetId });
    await until(async () => !(await b.targets((t) => t.type === "service_worker" && t.url.includes(ID))).length, 3000);
    const before = links(b).length;
    await press(page, "Download"); await until(async () => (await texts(page)).filter((t) => t.text === "Download").length === 2); await press(page, "Download", 1);
    await until(() => links(b).length > before);
    expect("kind", links(b).at(-1).m.candidate.kind, "hls");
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
    const page = await b.open("https://www.youtube.com/hls"); await sleep(1500);
    expect("texts", (await texts(page)).length, 0);
    expect("script", await page.inside("1", ID).catch(() => "none"), "none");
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
async function popups(b, where) {
  const LIST = [
    ["site.test/direct", "Media found", ["v.mp4"]], ["site.test/hls", "Media found", ["master.m3u8"]], ["site.test/dash", "Media found", ["manifest.mpd"]],
    ["site.test/formats", "Media found", ["v.webm", "v.mp4"]], ["site.test/two-unclear", "cannot tell which stream", ["master.m3u8", "master.m3u8"]],
    ["site.test/drm", "Protected by DRM", []], ["site.test/pieces", "in pieces", []], ["site.test/text", "No download found", []],
    ["site.test/known-media", "X: download not allowed", []], ["site.test/blog", "Vimeo: download not allowed", []],
    ["www.youtube.com/watch", "YouTube: download not allowed", []], ["www.netflix.com/watch", "Protected by DRM", []],
    ["site.test/outer", where === "on" ? "Media found" : "another site", where === "on" ? ["master.m3u8"] : []],
  ];
  for (const [url, state, names] of LIST) await test(`popup (${where}) ${url}`, async () => {
    const page = await b.open(`https://${url}`);
    try {
      await until(() => page.run(`[...document.querySelectorAll("video")].every((v) => v.currentTime > 0) && document.readyState === "complete"`), 5000);
      await sleep(1500);
      await b.cdp("Target.activateTarget", { targetId: page.targetId });
      const [tab] = await b.targets((t) => t.type === "tab" && t.url === `https://${url}`);
      await b.cdp("Extensions.triggerAction", { id: ID, targetId: tab.targetId });
      const t = await until(async () => (await b.targets((t) => t.url === POPUP && t.type !== "tab" && t.targetId !== b.popup.targetId))[0]);
      if (!t) throw new Error("the popup did not open");
      const p = await b.attach(t.targetId);
      await until(() => p.run(`document.getElementById("state").textContent.startsWith("Connected")`));
      await p.run(`document.getElementById("find").click()`);
      await until(() => p.run(`!document.getElementById("find").disabled && !document.getElementById("panel").hidden`), 20_000);
      const text = await p.run(`document.getElementById("panel").innerText + document.getElementById("note").textContent`);
      const found = await p.run(`[...document.querySelectorAll("#links li > span")].map((s) => s.textContent)`);
      await p.close();
      if (!text.includes(state)) throw new Error(`said ${JSON.stringify(text)}`);
      expect("links", found.sort(), [...names].sort());
    } finally { await page.close(); }
  });
}

const [on, off] = await Promise.all([start(true), start(false)]);
try {
  await Promise.all([
    (async () => { await detection(on); await popups(on, "on"); await button(on); })(),
    (async () => {
      await test("asks for no website access at first", async () => {
        const p = await off.popup.run(`chrome.permissions.getAll()`);
        expect("permissions", [p.origins, p.permissions.sort()], [[], ["activeTab", "contextMenus", "nativeMessaging", "scripting", "storage"]]);
      });
      await popups(off, "off");
    })(),
  ]);
} finally {
  await Promise.all([on.stop(), off.stop()]); site.stop();
}
console.log(`\n${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
