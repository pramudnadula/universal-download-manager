import { useCallback, useEffect, useState } from "react";
import { api, type CategoryRule, type Destination, type Schedule, type Settings } from "./api";
import { clock, minuteOf } from "./format";
import type { Run } from "./AddForm";
import { BrowserSettings } from "./Browsers";
import { AssistantSettings, RulesSettings, WebsiteSettings } from "./Extras";

const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

export function SettingsPage({ run }: { run: Run }) {
  const [s, setS] = useState<Settings | null>(null);
  const [folders, setFolders] = useState<Destination[]>([]);
  const [schedules, setSchedules] = useState<Schedule[]>([]);
  const [rules, setRules] = useState<CategoryRule[]>([]);
  const [saved, setSaved] = useState("");
  const load = useCallback(() => run(Promise.all([
    api.settings().then(setS), api.destinations().then(setFolders), api.schedules().then(setSchedules), api.rules().then(setRules),
  ])), [run]);
  useEffect(() => void load(), [load]);
  if (!s) return null;
  const done = (what: string) => setSaved(`${what} saved.`);
  const edit = (i: number, change: Partial<CategoryRule>) => setRules(rules.map((r, n) => (n === i ? { ...r, ...change } : r)));
  const editTime = (i: number, change: Partial<Schedule>) => setSchedules(schedules.map((r, n) => (n === i ? { ...r, ...change } : r)));

  return (
    <div className="settings">
      <p role="status" className="saved">{saved}</p>
      <form onSubmit={(e) => { e.preventDefault(); void run(api.saveSettings(s).then((n) => { setS(n); done("Download settings"); })); }}>
        <h2>Downloads</h2>
        <label>Downloads at the same time<input type="number" min={1} max={10} required value={s.maxActive} onChange={(e) => setS({ ...s, maxActive: e.target.valueAsNumber || 1 })} /></label>
        <label>Connections for each download<input type="number" min={1} max={8} required value={s.connections} onChange={(e) => setS({ ...s, connections: e.target.valueAsNumber || 1 })} /></label>
        <label>Speed limit in kB/s (0 for none)<input type="number" min={0} required value={s.speedLimitBps / 1000} onChange={(e) => setS({ ...s, speedLimitBps: Math.round((e.target.valueAsNumber || 0) * 1000) })} /></label>
        <label>Video quality<select value={s.maxHeight ?? ""} onChange={(e) => setS({ ...s, maxHeight: e.target.value ? Number(e.target.value) : null })}>
          <option value="">Best available</option>{[2160, 1440, 1080, 720, 480].map((h) => <option key={h} value={h}>Up to {h}p</option>)}</select></label>
        <label>Blocked sites, one on each line<textarea rows={3} value={s.blockedHosts.join("\n")} onChange={(e) => setS({ ...s, blockedHosts: e.target.value.split("\n") })} /></label>
        <button className="primary">Save</button>
      </form>

      <BrowserSettings run={run} />
      <WebsiteSettings run={run} />

      <section>
        <h2>Folders</h2>
        <ul className="plain">{folders.map((f) => <li key={f.id}><strong>{f.label}</strong>{f.isDefault && " (default)"}<div className="hint">{f.path}</div></li>)}</ul>
        <div className="row">
          <button onClick={() => void run(api.chooseDestination(true).then(load))}>Change default folder</button>
          <button onClick={() => void run(api.chooseDestination(false).then(load))}>Add folder</button>
        </div>
      </section>

      <form onSubmit={(e) => { e.preventDefault(); void run(api.saveRules(rules).then(() => done("Categories"))); }}>
        <h2>Categories</h2>
        <p className="hint">The first matching rule decides a file's category and folder.</p>
        {rules.map((r, i) => (
          <fieldset key={i} className="row"><legend className="sr">Rule {i + 1}</legend>
            <label>Category<input required value={r.category} onChange={(e) => edit(i, { category: e.target.value })} /></label>
            <label>When the<select value={r.field} onChange={(e) => edit(i, { field: e.target.value })}>
              <option value="extension">file type is</option><option value="host">site is</option><option value="filename">name contains</option></select></label>
            <label>Value<input required value={r.pattern} placeholder={r.field === "extension" ? "mp4, mkv" : ""} onChange={(e) => edit(i, { pattern: e.target.value })} /></label>
            <label>Folder<select value={r.destinationId ?? ""} onChange={(e) => edit(i, { destinationId: e.target.value ? Number(e.target.value) : null })}>
              <option value="">Default</option>{folders.map((f) => <option key={f.id} value={f.id}>{f.label}</option>)}</select></label>
            <button type="button" onClick={() => setRules(rules.filter((_, n) => n !== i))}>Delete</button>
          </fieldset>
        ))}
        <div className="row">
          <button type="button" onClick={() => setRules([...rules, { category: "", destinationId: null, field: "extension", pattern: "" }])}>Add rule</button>
          <button className="primary">Save</button>
        </div>
      </form>

      <section>
        <h2>Schedules</h2>
        <p className="hint">Downloads given a schedule run only during its hours. Its speed limit applies to everything.</p>
        {schedules.map((t, i) => (
          <form key={t.id || `new${i}`} className="schedule" onSubmit={(e) => { e.preventDefault(); void run(api.saveSchedule(t).then(() => { done("Schedule"); return load(); })); }}>
            <div className="row">
              <label>Name<input required value={t.name} onChange={(e) => editTime(i, { name: e.target.value })} /></label>
              <label>From<input type="time" required value={clock(t.startMinute)} onChange={(e) => editTime(i, { startMinute: minuteOf(e.target.value) })} /></label>
              <label>To<input type="time" required value={clock(t.endMinute)} onChange={(e) => editTime(i, { endMinute: minuteOf(e.target.value) })} /></label>
              <label>Limit in kB/s<input type="number" min={0} value={(t.speedLimitBps ?? 0) / 1000} onChange={(e) => editTime(i, { speedLimitBps: Math.round(e.target.valueAsNumber * 1000) || null })} /></label>
            </div>
            <div className="row">
              {DAYS.map((d, bit) => <label key={d} className="check"><input type="checkbox" checked={!!(t.daysMask & (1 << bit))}
                onChange={() => editTime(i, { daysMask: t.daysMask ^ (1 << bit) })} />{d}</label>)}
              <label className="check"><input type="checkbox" checked={t.enabled} onChange={(e) => editTime(i, { enabled: e.target.checked })} />On</label>
              <button className="primary" disabled={!t.daysMask}>Save</button>
              <button type="button" onClick={() => t.id ? void run(api.deleteSchedule(t.id).then(load)) : setSchedules(schedules.filter((_, n) => n !== i))}>Delete</button>
            </div>
          </form>
        ))}
        <button onClick={() => setSchedules([...schedules, { id: 0, name: "Night", daysMask: 127, startMinute: 60, endMinute: 360, speedLimitBps: null, enabled: true }])}>Add schedule</button>
      </section>

      <RulesSettings run={run} />
      <AssistantSettings run={run} />
    </div>
  );
}
