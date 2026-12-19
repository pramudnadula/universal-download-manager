import { useCallback, useEffect, useState } from "react";
import { api, type BrowserState, type Extension } from "./api";
import type { Run } from "./AddForm";

const title = (e: Extension) =>
  `${e.ours ? "Universal Download Manager extension" : "Unknown extension"} in ${e.browser === "firefox" ? "Firefox" : "a Chromium browser"}`;

function useBrowsers(run: Run) {
  const [state, setState] = useState<BrowserState | null>(null);
  const load = useCallback(() => run(api.browsers().then(setState)), [run]);
  useEffect(() => {
    void load();
    const stop = api.onLink(() => void load());
    return () => void stop.then((f) => f());
  }, [load]);
  return [state, load] as const;
}

/** Shown on every page while an extension waits for a decision. */
export function ExtensionRequests({ run }: { run: Run }) {
  const [state] = useBrowsers(run);
  return <>{state?.waiting.map((e) => (
    <div key={e.browser + e.extensionId} className="note" role="alert">
      <div className="grow"><strong>{title(e)} wants to add downloads</strong>
        <p>{e.ours ? "Allow it if you just installed it." : `Allow it only if you know this extension. Its ID is ${e.extensionId}.`}</p></div>
      <button onClick={() => void run(api.decide(e, true))}>Allow</button>
      <button onClick={() => void run(api.decide(e, false))}>Deny</button>
    </div>
  ))}</>;
}

export function BrowserSettings({ run }: { run: Run }) {
  const [state, load] = useBrowsers(run);
  if (!state) return null;
  const act = (w: Promise<void>) => void run(w.then(load));
  return (
    <section>
      <h2>Browsers</h2>
      {!state.available && <p className="hint">The browser connection is not available on this computer.</p>}
      <p className="hint">Connecting adds a small settings file to the browser, so its extension can find this app.</p>
      {state.browsers.map((b) => (
        <div key={b.name} className="row"><span className="who">{b.name}{b.withChrome && <span className="hint"> (shares Chrome's connection)</span>}</span>
          {b.connected ? <button onClick={() => act(api.disconnectBrowser(b.name))}>Disconnect</button>
            : <button onClick={() => act(api.connectBrowser(b.name))}>Connect</button>}</div>
      ))}
      {state.approved.map((e) => (
        <div key={e.browser + e.extensionId} className="row"><span className="who">{title(e)}</span>
          <button onClick={() => act(api.revoke(e))}>Remove access</button></div>
      ))}
    </section>
  );
}
