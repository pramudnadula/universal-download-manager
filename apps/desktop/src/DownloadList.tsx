import { useEffect, useRef, useState } from "react";
import { api, type Download, type Progress, type Verdict } from "./api";
import { helpText } from "./Extras";
import { statusLine } from "./format";
import type { Run } from "./AddForm";

const ROW = 72;

/** Draws only the rows on screen, so very long lists stay fast. */
export function DownloadList({ items, progress, run, empty, loaded }: {
  items: Download[]; progress: ReadonlyMap<string, Progress>; run: Run; empty: string; loaded: boolean;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [view, setView] = useState({ top: 0, height: 600 });
  const [link, setLink] = useState<Download | null>(null);
  const [advice, setAdvice] = useState<{ name: string; text: string } | null>(null);
  const explain = (d: Download) => {
    setAdvice({ name: d.name, text: "Asking the assistant" });
    return run(api.explain(d.id).then((h) => setAdvice({ name: d.name, text: helpText(h) }), (e) => { setAdvice(null); throw e; }));
  };
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const read = () => setView({ top: el.scrollTop, height: el.clientHeight });
    const watch = new ResizeObserver(read);
    watch.observe(el);
    read();
    return () => watch.disconnect();
  }, []);
  const first = Math.max(0, Math.floor(view.top / ROW) - 5);
  const last = Math.min(items.length, Math.ceil((view.top + view.height) / ROW) + 5);

  return (
    <>
      {advice && <div className="note" role="status"><div className="grow"><strong className="clip">{advice.name}</strong><p>{advice.text}</p></div>
        <button onClick={() => setAdvice(null)}>Close</button></div>}
      <div ref={box} className="list" onScroll={(e) => setView({ top: e.currentTarget.scrollTop, height: e.currentTarget.clientHeight })}>
        {loaded && !items.length && <p className="empty">{empty}</p>}
        <ul style={{ height: items.length * ROW }}>
          {items.slice(first, last).map((d, i) => (
            <li key={d.id} style={{ top: (first + i) * ROW, height: ROW }} aria-setsize={items.length} aria-posinset={first + i + 1}>
              <Row d={d} p={d.state === "running" ? progress.get(d.id) : undefined} run={run} onNewLink={() => setLink(d)} onExplain={() => explain(d)} />
            </li>
          ))}
        </ul>
      </div>
      {link && <NewLink d={link} run={run} close={() => setLink(null)} />}
    </>
  );
}

function Row({ d, p, run, onNewLink, onExplain }: { d: Download; p?: Progress; run: Run; onNewLink: () => void; onExplain: () => unknown }) {
  const [ask, setAsk] = useState(false);
  const got = p?.received ?? d.received, total = p?.total ?? d.total;
  const unfinished = !["completed", "cancelled"].includes(d.state);
  const act = (label: string, f: () => unknown) =>
    <button aria-label={`${label} ${d.name}`} onClick={() => void f()}>{label}</button>;
  return (
    <div className={`item ${d.state}`}>
      <div className="grow">
        <div className="name" title={d.path}>{d.name}</div>
        {unfinished && d.state !== "failed" && <progress aria-label={`Progress of ${d.name}`} max={total ?? 1}
          value={total === null ? (d.state === "running" ? undefined : 0) : total === 0 ? 1 : got} />}
        <div className="status"><span className="clip">{statusLine(d, p)}</span><span className="site">{d.site}</span></div>
      </div>
      <div className="actions">
        {ask ? <>
          <span>Delete unfinished data?</span>
          {act("Delete", () => { setAsk(false); return run(api.remove(d.id)); })}
          {act("Keep", () => setAsk(false))}
        </> : <>
          {["running", "queued", "checking"].includes(d.state) && act("Pause", () => run(api.pause(d.id)))}
          {d.state === "paused" && act("Resume", () => run(api.resume(d.id)))}
          {["failed", "cancelled"].includes(d.state) && act("Try again", () => run(api.resume(d.id)))}
          {["failed", "paused"].includes(d.state) && act("New link", onNewLink)}
          {d.state === "failed" && act("Explain", onExplain)}
          {d.state === "queued" && act(d.priority > 0 ? "Normal" : "First", () => run(api.setPriority(d.id, d.priority > 0 ? 0 : 1)))}
          {d.state === "completed" && act("Open", () => run(api.open(d.id)))}
          {d.state === "completed" && act("Show", () => run(api.reveal(d.id)))}
          {d.state !== "processing" && act("Remove", () => unfinished && got > 0 ? setAsk(true) : run(api.remove(d.id)))}
        </>}
      </div>
    </div>
  );
}

function NewLink({ d, run, close }: { d: Download; run: Run; close: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [url, setUrl] = useState("");
  const [verdict, setVerdict] = useState<Verdict | null>(null);
  useEffect(() => dialog.current?.showModal(), []);
  const save = (confirmed: boolean) => run(api.replaceLink(d.id, url, confirmed).then((r) => {
    if (r.result === "not_allowed") setVerdict(r.verdict); else close();
  }));
  return (
    <dialog ref={dialog} onClose={close} aria-labelledby="new-link">
      <form onSubmit={(e) => { e.preventDefault(); void save(verdict?.decision === "needs_confirmation"); }}>
        <h2 id="new-link">New link for {d.name}</h2>
        <p>Saved progress is used only if the site still has the same file.</p>
        <label>Link<input type="url" required autoFocus value={url} onChange={(e) => { setUrl(e.target.value); setVerdict(null); }} /></label>
        {verdict && <p role="alert">{verdict.message}</p>}
        <div className="row end">
          <button type="button" onClick={close}>Cancel</button>
          <button className="primary" disabled={verdict?.decision === "refused"}>
            {verdict?.decision === "needs_confirmation" ? "Continue anyway" : "Continue download"}
          </button>
        </div>
      </form>
    </dialog>
  );
}
