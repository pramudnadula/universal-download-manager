import { useEffect, useState, type FormEvent } from "react";
import { api, type Destination, type Qualities, type Schedule, type SiteInfo, type Verdict } from "./api";
import { helpText } from "./Extras";
import { isStream, length, linksIn } from "./format";

export type Run = (work: Promise<unknown>) => Promise<void>;

export function AddForm({ run }: { run: Run }) {
  const [text, setText] = useState("");
  const [more, setMore] = useState(false);
  const [name, setName] = useState("");
  const [folder, setFolder] = useState<number | null>(null);
  const [schedule, setSchedule] = useState<number | null>(null);
  const [folders, setFolders] = useState<Destination[]>([]);
  const [schedules, setSchedules] = useState<Schedule[]>([]);
  const [notes, setNotes] = useState<{ url: string; verdict: Verdict; maxHeight: number | null; site?: SiteInfo | null }[]>([]);
  const [tip, setTip] = useState("");
  const links = linksIn(text);
  const stream = links.length === 1 && isStream(links[0]!) ? links[0]! : null;
  const [found, setFound] = useState<{ url: string; answer: Qualities } | null>(null);
  const [height, setHeight] = useState<number | null>(null);
  const quality = found && found.url === stream ? found.answer : null;
  const look = (url: string, confirmed: boolean) =>
    void run(api.qualities(url, confirmed).then((answer) => { setFound({ url, answer }); setHeight(null); }));
  const suggest = () => run(api.suggestName(name.trim()).then((h) => {
    if (h.status === "ok") setName(h.suggestion);
    setTip(h.status === "ok" ? "" : helpText(h));
  }));

  useEffect(() => {
    if (more) void run(Promise.all([api.destinations().then(setFolders), api.schedules().then(setSchedules)]));
  }, [more, run]);

  const add = async (urls: string[], confirmed: boolean, maxHeight: number | null) => {
    const refused: typeof notes = [];
    for (const url of urls) {
      const r = await api.add(url, {
        name: urls.length === 1 && name.trim() ? name.trim() : null,
        destinationId: folder, scheduleId: schedule, privateAddressConfirmed: confirmed, maxHeight,
      });
      if (r.result === "not_allowed") refused.push({ url, verdict: r.verdict, maxHeight });
    }
    setNotes((old) => [...old.filter((n) => !urls.includes(n.url)), ...refused]);
    // The answer is already shown. The title and picture follow when they arrive.
    for (const { url, verdict } of refused) {
      if (verdict.reason !== "site_not_authorised" && verdict.reason !== "drm_protected") continue;
      void api.describeSite(url).then((site) => setNotes((old) => old.map((n) => (n.url === url ? { ...n, site } : n))), () => {});
    }
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!links.length) return;
    void run(add(links, false, quality?.result === "found" ? height : null).then(() => { setText(""); setName(""); setFound(null); setHeight(null); }));
  };

  return (
    <form className="add" onSubmit={submit}>
      <div className="row">
        <label className="grow">
          <span className="sr">Links to download</span>
          <textarea rows={Math.min(6, Math.max(1, text.split("\n").length))} value={text} spellCheck={false}
            placeholder="Paste one or more links" onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); e.currentTarget.form?.requestSubmit(); } }} />
        </label>
        <button type="submit" className="primary" disabled={!links.length}>{links.length > 1 ? `Download ${links.length}` : "Download"}</button>
        <button type="button" aria-expanded={more} onClick={() => setMore(!more)}>Options</button>
      </div>
      {text.trim() && !links.length && <p className="hint">Enter a link that starts with https:// or http://.</p>}
      {stream && (
        <div className="row">
          {!quality && <button type="button" onClick={() => look(stream, false)}>Choose quality</button>}
          {quality?.result === "found" && (quality.heights.length > 1
            ? <label>Quality <select value={height ?? ""} onChange={(e) => setHeight(e.target.value ? Number(e.target.value) : null)}>
              <option value="">Use my setting</option>
              {quality.heights.map((h) => <option key={h} value={h}>{h}p</option>)}
            </select></label>
            : <span className="hint" role="status">This stream has one quality.</span>)}
          {quality?.result === "not_allowed" && <span className="hint" role="status">{quality.verdict.message}</span>}
          {quality?.result === "not_allowed" && quality.verdict.decision === "needs_confirmation" &&
            <button type="button" onClick={() => look(stream, true)}>Read it anyway</button>}
        </div>
      )}
      {more && (
        <div className="options">
          <label>File name<input value={name} disabled={links.length > 1} placeholder="Use the site's name" onChange={(e) => setName(e.target.value)} />
            {name.trim() && <button type="button" onClick={() => void suggest()}>Suggest a better name</button>}
            {tip && <span className="hint" role="status">{tip}</span>}</label>
          <label>Folder
            <select value={folder ?? ""} onChange={(e) => setFolder(e.target.value ? Number(e.target.value) : null)}>
              <option value="">Automatic</option>
              {folders.map((f) => <option key={f.id} value={f.id}>{f.label}</option>)}
            </select>
          </label>
          <label>Schedule
            <select value={schedule ?? ""} onChange={(e) => setSchedule(e.target.value ? Number(e.target.value) : null)}>
              <option value="">Start now</option>
              {schedules.map((s) => <option key={s.id} value={s.id}>{s.name}</option>)}
            </select>
          </label>
        </div>
      )}
      {notes.map(({ url, verdict, maxHeight, site }) => (
        <div key={url} className={`note ${verdict.decision}`} role="status">
          {site?.thumbnail && <img src={site.thumbnail} alt="" />}
          <div className="grow"><strong className="clip">{site?.title ?? url}</strong>
            {site && (site.author || site.seconds) && <p className="hint">{[site.author, site.seconds && length(site.seconds)].filter(Boolean).join(" \u00b7 ")}</p>}
            <p>{verdict.message}</p></div>
          {site?.official && <button type="button" onClick={() => void run(api.openOfficial(site.site))}>{site.official.label}</button>}
          {verdict.decision === "needs_confirmation" &&
            <button type="button" onClick={() => void run(add([url], true, maxHeight))}>Download anyway</button>}
          <button type="button" onClick={() => setNotes(notes.filter((n) => n.url !== url))}>Dismiss</button>
        </div>
      ))}
    </form>
  );
}
