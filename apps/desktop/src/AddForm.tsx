import { useEffect, useState, type FormEvent } from "react";
import { api, type Destination, type Options, type Pick, type Schedule, type SiteInfo, type Verdict } from "./api";
import { helpText } from "./Extras";
import { isOn, isStream, length, linksIn, optionText, trackText } from "./format";

export type Run = (work: Promise<unknown>) => Promise<void>;

interface Note { url: string; verdict?: Verdict; duplicate?: { name: string; finished: boolean }; pick: Pick | null; confirmed: boolean; site?: SiteInfo | null }

export function AddForm({ run }: { run: Run }) {
  const [text, setText] = useState("");
  const [more, setMore] = useState(false);
  const [name, setName] = useState("");
  const [folder, setFolder] = useState<number | null>(null);
  const [schedule, setSchedule] = useState<number | null>(null);
  const [folders, setFolders] = useState<Destination[]>([]);
  const [schedules, setSchedules] = useState<Schedule[]>([]);
  const [notes, setNotes] = useState<Note[]>([]);
  const [tip, setTip] = useState("");
  const links = linksIn(text);
  const [hosts, setHosts] = useState<string[]>([]);
  const [looking, setLooking] = useState(false);
  const stream = links.length === 1 && (isStream(links[0]!) || isOn(links[0]!, hosts)) ? links[0]! : null;
  const [found, setFound] = useState<{ url: string; answer: Options } | null>(null);
  // "v" and "s" tell a video from a sound track.
  const [choice, setChoice] = useState("");
  const [sound, setSound] = useState("");
  const [subtitle, setSubtitle] = useState("");
  const answer = found && found.url === stream ? found.answer : null;
  const options = answer?.result === "found" ? answer : null;
  const forget = () => { setFound(null); setChoice(""); setSound(""); setSubtitle(""); };
  const picked = (): Pick | null => {
    if (!options) return null;
    const id = choice.slice(1);
    if (choice.startsWith("s")) return { sound: id };
    const pick = { ...(id && { video: id }), ...(id && sound && { sound }), ...(subtitle && { subtitle }) };
    return Object.keys(pick).length ? pick : null;
  };
  const look = (url: string, confirmed: boolean) => {
    setLooking(true);
    void run(api.options(url, confirmed).then((answer) => { forget(); setFound({ url, answer }); }).finally(() => setLooking(false)));
  };
  const suggest = () => run(api.suggestName(name.trim()).then((h) => {
    if (h.status === "ok") setName(h.suggestion);
    setTip(h.status === "ok" ? "" : helpText(h));
  }));

  useEffect(() => void run(api.tools().then((t) => setHosts(t.on ? t.hosts : []))), [run]);
  useEffect(() => {
    if (more) void run(Promise.all([api.destinations().then(setFolders), api.schedules().then(setSchedules)]));
  }, [more, run]);

  const add = async (urls: string[], confirmed: boolean, pick: Pick | null, allowDuplicate = false) => {
    const refused: Note[] = [];
    for (const url of urls) {
      const r = await api.add(url, {
        name: urls.length === 1 && name.trim() ? name.trim() : null,
        destinationId: folder, scheduleId: schedule, privateAddressConfirmed: confirmed, pick, allowDuplicate,
      });
      if (r.result === "not_allowed") refused.push({ url, verdict: r.verdict, pick, confirmed });
      if (r.result === "duplicate") refused.push({ url, duplicate: r, pick, confirmed });
    }
    setNotes((old) => [...old.filter((n) => !urls.includes(n.url)), ...refused]);
    // The answer is already shown. The title and picture follow when they arrive.
    for (const { url, verdict } of refused) {
      if (verdict?.reason !== "site_not_authorised" && verdict?.reason !== "drm_protected") continue;
      void api.describeSite(url).then((site) => setNotes((old) => old.map((n) => (n.url === url ? { ...n, site } : n))), () => {});
    }
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!links.length) return;
    void run(add(links, false, picked()).then(() => { setText(""); setName(""); forget(); }));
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
          {!answer && <button type="button" disabled={looking} onClick={() => look(stream, false)}>{looking ? "Reading the qualities" : "Choose quality"}</button>}
          {options && (options.videos.length + options.sounds.length > 1
            ? <label>Quality <select value={choice} onChange={(e) => setChoice(e.target.value)}>
              <option value="">Use my setting</option>
              {options.videos.map((o) => <option key={o.id} value={`v${o.id}`}>{optionText(o)}</option>)}
              {options.videos.length > 0 && options.sounds.map((o) => <option key={o.id} value={`s${o.id}`}>{optionText(o, true)}</option>)}
            </select></label>
            : <span className="hint" role="status">This video has one quality{options.videos[0]?.size ? `: ${optionText(options.videos[0])}` : "."}</span>)}
          {options && options.sounds.length > 1 && choice.startsWith("v") &&
            <label>Sound <select value={sound} onChange={(e) => setSound(e.target.value)}>
              <option value="">Main sound</option>
              {options.sounds.map((o, i) => <option key={o.id} value={o.id}>{trackText(o) || `Sound ${i + 1}`}</option>)}
            </select></label>}
          {options && options.subtitles.length > 0 && !choice.startsWith("s") &&
            <label>Subtitles <select value={subtitle} onChange={(e) => setSubtitle(e.target.value)}>
              <option value="">None</option>
              {options.subtitles.map((o, i) => <option key={o.id} value={o.id}>{trackText(o) || `Subtitles ${i + 1}`}</option>)}
            </select></label>}
          {options?.ffmpegMissing && <span className="hint" role="status">More options are available with FFmpeg.</span>}
          {answer?.result === "not_allowed" && <span className="hint" role="status">{answer.verdict.message}</span>}
          {answer?.result === "not_allowed" && answer.verdict.decision === "needs_confirmation" &&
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
      {notes.map(({ url, verdict, duplicate, pick, confirmed, site }) => (
        <div key={url} className={`note ${verdict?.decision ?? "needs_confirmation"}`} role="status">
          {site?.thumbnail && <img src={site.thumbnail} alt="" />}
          <div className="grow"><strong className="clip">{site?.title ?? url}</strong>
            {site && (site.author || site.seconds) && <p className="hint">{[site.author, site.seconds && length(site.seconds)].filter(Boolean).join(" \u00b7 ")}</p>}
            <p>{verdict?.message ?? (duplicate?.finished ? `You already saved this as “${duplicate.name}”.` : `“${duplicate?.name}” is already on the list.`)}</p>
            {site && <dl className="facts"><dt>Details</dt><dd>{site.lookupText}</dd><dt>Official way</dt><dd>{site.officialWay ?? "None found."}</dd></dl>}</div>
          {site?.official && <button type="button" onClick={() => void run(api.openOfficial(site.site))}>{site.official.label}</button>}
          {verdict?.decision === "needs_confirmation" &&
            <button type="button" onClick={() => void run(add([url], true, pick))}>Download anyway</button>}
          {duplicate && <button type="button" onClick={() => void run(add([url], confirmed, pick, true))}>Download again</button>}
          <button type="button" onClick={() => setNotes(notes.filter((n) => n.url !== url))}>Dismiss</button>
        </div>
      ))}
    </form>
  );
}
