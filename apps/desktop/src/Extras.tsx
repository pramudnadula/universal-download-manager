import { useCallback, useEffect, useState } from "react";
import { api, type Assistant, type DataClass, type Help, type NewAssistant, type RulesInfo } from "./api";
import type { Run } from "./AddForm";

const DATA: [DataClass, string][] = [
  ["error_code", "Error codes, to explain failures"], ["host", "Site names, to explain failures better"], ["filename", "File names, to suggest better ones"],
];
export function helpText(h: Help): string {
  if (h.status === "ok") return h.suggestion;
  if (h.status === "off") return "Set up the assistant in Settings first.";
  if (h.status === "failed") return h.message;
  return `Nothing was sent. Allow "${DATA.find(([d]) => d === h.missing)![1]}" in Settings first.`;
}

export function RulesSettings({ run }: { run: Run }) {
  const [rules, setRules] = useState<RulesInfo[]>([]);
  const [offer, setOffer] = useState<RulesInfo | null>(null);
  const load = useCallback(() => run(api.siteRules().then(setRules)), [run]);
  useEffect(() => void load(), [load]);
  const decide = (agree: boolean) => run(api.installRules(agree).then(() => { setOffer(null); return load(); }));
  return (
    <section>
      <h2>Site rules</h2>
      <p className="hint">Signed files that turn a page link into the link of the file. The download rules still apply to the result.</p>
      {rules.map((r) => (
        <div key={r.id} className="row"><span className="who">{r.name} (version {r.version})<span className="hint"> {r.sites.join(", ")}</span></span>
          <label className="check"><input type="checkbox" checked={r.enabled} onChange={(e) => void run(api.enableRules(r.id, e.target.checked).then(load))} />On</label>
          <button onClick={() => void run(api.removeRules(r.id).then(load))}>Remove</button></div>
      ))}
      {offer ? (
        <div className="note"><div className="grow"><strong>Install {offer.name}?</strong>
          <p>It changes links on: {offer.sites.join(", ")}</p><p>Publisher: {offer.publisherKey.slice(0, 16)}</p></div>
          <button onClick={() => void decide(true)}>Install</button><button onClick={() => void decide(false)}>Cancel</button></div>
      ) : <button onClick={() => void run(api.chooseRules().then(setOffer))}>Add rules file</button>}
    </section>
  );
}

const EMPTY: NewAssistant = { kind: "local", model: "", endpoint: "http://127.0.0.1:11434", apiKey: null };

export function AssistantSettings({ run }: { run: Run }) {
  const [now, setNow] = useState<Assistant | null>(null);
  const [form, setForm] = useState(EMPTY);
  const load = useCallback(() => run(api.assistant().then(setNow)), [run]);
  useEffect(() => void load(), [load]);
  if (now) return (
    <section>
      <h2>Assistant</h2>
      <p>{now.name}, model {now.model}. {now.kind === "local" ? "Data stays on this computer." : "Allowed data is sent to Anthropic."}</p>
      <fieldset><legend className="hint">Data it may use. Full links, cookies and browsing history are never sent.</legend>
        {DATA.map(([d, label]) => <label key={d} className="check"><input type="checkbox" checked={now.allowed.includes(d)}
          onChange={(e) => void run(api.allowData(d, e.target.checked).then(load))} />{label}</label>)}</fieldset>
      <button onClick={() => void run(api.removeAssistant().then(load))}>Turn off and delete key</button>
    </section>
  );
  const remote = form.kind === "remote";
  return (
    <form onSubmit={(e) => {
      e.preventDefault();
      void run(api.setAssistant({ ...form, endpoint: remote ? null : form.endpoint }).then(() => { setForm(EMPTY); return load(); }));
    }}>
      <h2>Assistant</h2>
      <p className="hint">Off. It can explain failed downloads and suggest file names. It cannot start downloads.</p>
      <label>Provider<select value={form.kind} onChange={(e) => setForm({ ...EMPTY, kind: e.target.value as NewAssistant["kind"] })}>
        <option value="local">Ollama on this computer</option><option value="remote">Claude by Anthropic</option></select></label>
      {remote ? <label>API key<input type="password" autoComplete="off" required value={form.apiKey ?? ""} onChange={(e) => setForm({ ...form, apiKey: e.target.value })} />
          <span className="hint">Saved in this computer's password store.</span></label>
        : <><label>Model<input required placeholder="Name shown by ollama list" value={form.model} onChange={(e) => setForm({ ...form, model: e.target.value })} /></label>
          <label>Address<input required value={form.endpoint ?? ""} onChange={(e) => setForm({ ...form, endpoint: e.target.value })} /></label></>}
      <button className="primary">Turn on</button>
    </form>
  );
}
