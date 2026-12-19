import { useCallback, useEffect, useMemo, useState } from "react";
import { api, messageOf, type Download, type Progress } from "./api";
import { AddForm } from "./AddForm";
import { ExtensionRequests } from "./Browsers";
import { DownloadList } from "./DownloadList";
import { Library } from "./Library";
import { SettingsPage } from "./SettingsPage";
import { bytes } from "./format";

type Page = "all" | "active" | "finished" | "library" | "settings";
const PAGES: [Page, string][] = [
  ["all", "All downloads"], ["active", "Active"], ["finished", "Finished"], ["library", "Library"], ["settings", "Settings"],
];
const isActive = (d: Download) => !["completed", "cancelled"].includes(d.state);

export function App() {
  const [page, setPage] = useState<Page>("all");
  const [downloads, setDownloads] = useState<ReadonlyMap<string, Download>>(new Map());
  const [progress, setProgress] = useState<ReadonlyMap<string, Progress>>(new Map());
  const [error, setError] = useState("");
  const [loaded, setLoaded] = useState(false);

  const run = useCallback(async (work: Promise<unknown>) => {
    try { setError(""); await work; } catch (e) { setError(messageOf(e)); }
  }, []);

  useEffect(() => {
    let off = false;
    const stops: (() => void)[] = [];
    const load = async () => {
      const list = await api.list();
      if (off) return;
      // Events that arrived during loading may be newer than the list.
      setDownloads((old) => new Map(list.map((d) => {
        const known = old.get(d.id);
        return [d.id, known && known.revision > d.revision ? known : d];
      })));
      setLoaded(true);
    };
    void run((async () => {
      const add = (f: () => void) => (off ? f() : void stops.push(f));
      add(await api.onEvent((e) => {
        if (e.type === "progress") setProgress(new Map(e.data.map((p) => [p.id, p])));
        else if (e.type === "removed") setDownloads((m) => { const n = new Map(m); n.delete(e.data); return n; });
        else setDownloads((m) => (m.get(e.data.id)?.revision ?? -1) > e.data.revision ? m : new Map(m).set(e.data.id, e.data));
      }));
      add(await api.onReload(() => void load()));
      await load();
    })());
    return () => { off = true; stops.forEach((f) => f()); };
  }, [run]);

  const all = useMemo(() => [...downloads.values()].sort((a, b) => b.createdAt - a.createdAt || (a.id < b.id ? 1 : -1)), [downloads]);
  const shown = useMemo(
    () => page === "active" ? all.filter(isActive) : page === "finished" ? all.filter((d) => d.state === "completed") : all,
    [all, page],
  );
  const running = all.filter((d) => d.state === "running");
  const speed = running.reduce((sum, d) => sum + (progress.get(d.id)?.bytesPerSecond ?? 0), 0);

  return (
    <div className="app">
      <nav aria-label="Main">
        {PAGES.map(([id, label]) => (
          <button key={id} aria-current={page === id ? "page" : undefined} onClick={() => { setPage(id); setError(""); }}>
            {label}
            {id === "active" && all.some(isActive) && <span className="count">{all.filter(isActive).length}</span>}
          </button>
        ))}
        <p className="total">{running.length ? `${running.length} running · ${bytes(speed)}/s` : "Nothing running"}</p>
      </nav>
      <main>
        <h1>{PAGES.find(([id]) => id === page)![1]}</h1>
        {error && <p role="alert" className="alert">{error}<button onClick={() => setError("")}>Dismiss</button></p>}
        <ExtensionRequests run={run} />
        {page === "library" ? <Library run={run} finished={all.filter((d) => d.state === "completed").length} />
          : page === "settings" ? <SettingsPage run={run} />
          : <>
            <AddForm run={run} />
            <DownloadList items={shown} progress={progress} run={run} loaded={loaded}
              empty={page === "active" ? "No active downloads." : page === "finished" ? "Nothing finished yet." : "Paste a link above to start your first download."} />
          </>}
      </main>
    </div>
  );
}
