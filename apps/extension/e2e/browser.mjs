// Starts a hidden browser with its own profile and drives it.
import { spawn } from "node:child_process";
import { existsSync } from "node:fs";

const PLACES = ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
  "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe", "/usr/bin/google-chrome", "/usr/bin/chromium"];
export const browserPath = process.env.BROWSER ?? PLACES.find((p) => existsSync(p));
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
/** Waits until `f` gives a true value, or gives up and returns undefined. */
export async function until(f, ms = 10_000) {
  for (const end = Date.now() + ms; ;) {
    let v; try { v = await f(); } catch { /* not ready */ }
    if (v) return v;
    if (Date.now() > end) return undefined;
    await sleep(80);
  }
}

/** Every address leads to the local website at `port`. Without it, the browser uses the internet. */
export async function startBrowser(profile, port) {
  const p = spawn(browserPath, ["--headless=new", `--user-data-dir=${profile}`, "--use-mock-keychain", "--no-first-run", "--disable-background-networking", "--disable-component-update",
    "--disable-sync", ...(port ? ["--ignore-certificate-errors", `--host-resolver-rules=MAP * 127.0.0.1:${port}`] : []), "--window-size=900,800", "--autoplay-policy=no-user-gesture-required",
    "--disable-backgrounding-occluded-windows", "--disable-renderer-backgrounding", "--disable-features=LocalNetworkAccessChecks,CalculateNativeWinOcclusion", "--remote-debugging-pipe", "--enable-unsafe-extension-debugging", "about:blank"], { stdio: ["ignore", "ignore", "ignore", "pipe", "pipe"] });
  let last = 0, buffer = "";
  const waiting = new Map(), heard = new Set();
  p.stdio[4].on("data", (d) => {
    buffer += d;
    for (let i; (i = buffer.indexOf("\0")) >= 0;) {
      const m = JSON.parse(buffer.slice(0, i)); buffer = buffer.slice(i + 1);
      const w = waiting.get(m.id); waiting.delete(m.id);
      if (w) m.error ? w.no(new Error(`${w.method}: ${m.error.message}`)) : w.ok(m.result);
      else for (const f of heard) f(m);
    }
  });
  const cdp = (method, params = {}, sessionId) => new Promise((ok, no) => {
    const id = ++last;
    waiting.set(id, { ok, no, method });
    setTimeout(() => waiting.delete(id) && no(new Error(`${method} took too long`)), 15_000).unref();
    p.stdio[3].write(`${JSON.stringify({ id, method, params, sessionId })}\0`);
  });
  const attach = async (targetId) => {
    const { sessionId } = await cdp("Target.attachToTarget", { targetId, flatten: true });
    const worlds = new Map();
    const note = (m) => {
      if (m.sessionId !== sessionId) return;
      if (m.method === "Runtime.executionContextCreated") worlds.set(m.params.context.id, m.params.context);
      if (m.method === "Runtime.executionContextDestroyed") worlds.delete(m.params.executionContextId);
      if (m.method === "Runtime.executionContextsCleared") worlds.clear();
    };
    heard.add(note);
    const send = (method, params) => cdp(method, params, sessionId);
    await send("Runtime.enable"); await send("DOM.enable");
    // Counts as the window in front, so that it draws and may go fullscreen.
    await send("Emulation.setFocusEmulationEnabled", { enabled: true }).catch(() => {});
    const run = async (expression, contextId) => {
      const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true, userGesture: true, ...(contextId && { contextId }) });
      if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
      return r.result.value;
    };
    return {
      targetId, send, run,
      /** Runs code beside the extension's own script in this page. */
      inside: async (code, extension) => {
        const world = [...worlds.values()].find((w) => w.origin === `chrome-extension://${extension}` && w.auxData?.type === "isolated");
        if (!world) throw new Error("the extension is not in this page");
        return run(code, world.id);
      },
      close: async () => { heard.delete(note); await cdp("Target.closeTarget", { targetId }).catch(() => {}); },
    };
  };
  return {
    cdp, attach,
    // Own windows, because a browser slows down pages behind others.
    open: async (url) => attach((await cdp("Target.createTarget", { url, newWindow: true })).targetId),
    targets: async (f) => (await cdp("Target.getTargets", { filter: [{}] })).targetInfos.filter(f),
    stop: async () => { await cdp("Browser.close").catch(() => {}); p.kill(); },
  };
}

/** The texts in the extension's closed boxes, which the page cannot read. */
export async function texts(page) {
  const { root } = await page.send("DOM.getDocument", { depth: -1, pierce: true });
  const out = [];
  const walk = (n, ours) => {
    if (ours && ["BUTTON", "P", "SPAN", "STRONG", "TH", "TD", "SMALL", "LABEL"].includes(n.nodeName)) {
      const text = (n.children ?? []).map((c) => c.nodeValue ?? "").join("");
      if (text) out.push({ text, id: n.backendNodeId });
    }
    for (const c of n.children ?? []) walk(c, ours);
    for (const s of n.shadowRoots ?? []) walk(s, ours || (s.shadowRootType === "closed" && (s.children ?? []).some((c) => c.nodeName === "STYLE")));
  };
  walk(root, false);
  return out;
}
export async function press(page, text, nth = 0) {
  const b = (await texts(page)).filter((t) => t.text === text)[nth];
  if (!b) throw new Error(`no button "${text}"`);
  const { model } = await page.send("DOM.getBoxModel", { backendNodeId: b.id });
  const [x1, y1, , , x2, y2] = model.content, at = { x: (x1 + x2) / 2, y: (y1 + y2) / 2, button: "left", clickCount: 1 };
  for (const type of ["mousePressed", "mouseReleased"]) await page.send("Input.dispatchMouseEvent", { type, ...at });
}
