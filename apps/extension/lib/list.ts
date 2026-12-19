import type { Offer } from "./media";
import { describe, optionText, progressText, qualityText, sizeText, trackText, type Choice, type Options, type Pick, type Reply } from "./protocol";

export interface Actions {
  options(offer: Offer): Promise<Reply>;
  add(offer: Offer, pick?: Pick, again?: boolean): Promise<Reply>;
  progress(id: string): Promise<Reply>;
}
export interface Places { list: HTMLElement; note: HTMLElement; jobs: HTMLElement }
interface Extra {
  /** Shows the file name of each link. */
  names: boolean;
  /** Answers that are already there, so nothing is asked twice. */
  known?: (offer: Offer) => Reply | undefined;
  /** Hears how far the newest download is. Empty when none is running. */
  running?: (text: string) => void;
}

/** Used in pages and in the extension's window. */
export const TABLE_STYLE = `
  .offer { display: grid; gap: 6px; min-width: 0; } .offer > span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tracks { display: flex; flex-wrap: wrap; gap: 8px; } .tracks label { display: grid; gap: 2px; flex: 1 1 120px; min-width: 0; font-size: 12px; } .tracks select { max-width: 100%; }
  table { width: 100%; border-collapse: collapse; } th { text-align: left; font-size: 12px; font-weight: 400; opacity: .75; }
  th, td { padding: 4px 8px 4px 0; vertical-align: middle; } th:last-child, td:last-child { padding-right: 0; text-align: right; } tbody tr { border-top: 1px solid #8884; }
  td small { display: block; opacity: .75; font-size: 11px; }
  .job { display: grid; gap: 2px; padding-top: 8px; } .job strong { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; } .job progress { width: 100%; accent-color: #14b8a6; }
`;

function nameOf(url: string): string {
  const last = new URL(url).pathname.split("/").pop() || url;
  try { return decodeURIComponent(last); } catch { return last; }
}
function make<K extends keyof HTMLElementTagNameMap>(tag: K, text = "", className = ""): HTMLElementTagNameMap[K] {
  return Object.assign(document.createElement(tag), { textContent: text, className });
}
function button(text: string, label: string): HTMLButtonElement {
  const b = make("button", text);
  b.type = "button"; b.setAttribute("aria-label", label);
  return b;
}
/** A list to choose one track from. The first entry changes nothing. */
function tracks(title: string, first: string | undefined, all: Choice[]) {
  const label = make("label", title), select = make("select");
  if (first !== undefined) select.add(new Option(first, ""));
  all.forEach((c, i) => select.add(new Option(trackText(c) || `${title} ${i + 1}`, c.id)));
  label.append(select);
  return { label, value: () => select.value || undefined };
}
const STOPPED = ["paused", "failed", "cancelled"];
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Shows how far one download is, until it ends or its place is gone. */
async function follow(id: string, name: string, jobs: HTMLElement, act: Actions, running: (text: string) => void) {
  const box = make("div", "", "job"), title = make("strong", name), bar = make("progress"), text = make("span", "Waiting in the app");
  bar.max = 1; bar.setAttribute("aria-label", `Progress of ${name}`);
  box.append(title, bar, text);
  jobs.prepend(box);
  let before: { at: number; received: number } | undefined, speed = 0;
  for (let misses = 0, pause = 800; box.isConnected && misses < 5; await wait(pause)) {
    const r = await act.progress(id);
    if (r.type !== "status") {
      misses++;
      // An older app does not answer this. The download is still running there.
      if (r.type === "error" && (r.code === "bad_request" || r.code === "version_mismatch")) break;
      continue;
    }
    misses = 0;
    const s = r.status, at = performance.now();
    if (before && s.state === "running") {
      const now = Math.max(0, s.received - before.received) / ((at - before.at) / 1000);
      speed = speed ? speed * 0.6 + now * 0.4 : now;
    }
    before = { at, received: s.received };
    if (s.name) { title.textContent = s.name; title.title = s.name; }
    text.textContent = progressText(s, s.state === "running" ? speed : 0);
    if (s.state === "completed") bar.value = 1;
    else if (s.total && s.state !== "failed") bar.value = Math.min(1, s.received / s.total);
    else bar.removeAttribute("value");
    running(s.state === "completed" ? "Saved" : s.state === "running" ? progressText(s) : "");
    if (s.state === "completed") return;
    // It can go on later, for example after a newer link.
    bar.hidden = STOPPED.includes(s.state);
    pause = bar.hidden ? 3000 : 800;
  }
  bar.remove();
  text.textContent = "The app shows the progress.";
  running("");
}

/** Shows what can be saved in a table, with one button for each option. */
export function showDownloads({ list, note, jobs }: Places, offers: Offer[], act: Actions, extra: Extra) {
  list.replaceChildren(...offers.map((offer) => {
    const file = nameOf(offer.url), li = make("li", "", "offer"), body = make("div", "", "offer"), name = make("span", file);
    name.title = offer.url;
    if (extra.names) li.append(name);
    li.append(body);

    const add = async (from: HTMLButtonElement, pick?: Pick, again = false) => {
      from.disabled = true;
      note.textContent = "Sending to the app";
      const r = await act.add(offer, pick, again);
      note.textContent = describe(r);
      from.disabled = false;
      body.querySelector("[data-again]")?.remove();
      if (r.type === "accepted") return void follow(r.id, offer.title ?? file, jobs, act, extra.running ?? (() => {}));
      if (r.type !== "duplicate") return;
      const more = button("Download again", `Download ${file} again`);
      more.dataset.again = "";
      more.addEventListener("click", () => void add(more, pick, true));
      body.append(more);
      more.focus();
    };
    const show = (o: Options) => {
      const sound = o.sounds.length > 1 && o.videos.length ? tracks("Sound", undefined, o.sounds) : undefined;
      const text = o.subtitles.length && o.videos.length ? tracks("Subtitles", "None", o.subtitles) : undefined;
      const row = (c: Choice, alone: boolean) => {
        const tr = make("tr"), format = make("td", c.format.toUpperCase() || "Video"), action = make("td");
        if (c.codec) format.append(make("small", c.codec));
        const b = button("Download", `Download ${optionText(c, alone)}`);
        b.addEventListener("click", () => {
          // A complete file has nothing to pick. An older app knows only the height.
          const main: Pick = offer.kind === "file" ? {} : alone ? { sound: c.id } : c.id ? { video: c.id } : c.height ? { maxHeight: c.height } : {};
          const pick = alone ? main : { ...main, ...(sound?.value() && { sound: sound.value() }), ...(text?.value() && { subtitle: text.value() }) };
          void add(b, Object.keys(pick).length ? pick : undefined);
        });
        action.append(b);
        tr.append(format, make("td", qualityText(c, alone)), make("td", sizeText(c)), action);
        return tr;
      };
      const table = make("table"), head = make("tr"), rows = make("tbody"), top = make("thead"), picks = make("div", "", "tracks");
      head.append(...["Format", "Quality", "Size", ""].map((t) => { const th = make("th", t); if (t) th.scope = "col"; return th; }));
      top.append(head);
      rows.append(...o.videos.map((c) => row(c, false)), ...o.sounds.map((c) => row(c, true)));
      table.append(top, rows);
      picks.append(...[sound, text].flatMap((t) => (t ? [t.label] : [])));
      body.replaceChildren(...(picks.childElementCount ? [picks] : []), table, ...(o.ffmpegMissing ? [make("p", "More options are available with FFmpeg.")] : []));
    };
    const load = async () => {
      let r = extra.known?.(offer);
      if (!r) {
        body.replaceChildren(make("p", offer.kind === "site" ? "Reading the qualities. This takes a few seconds." : "Reading the options"));
        r = await act.options(offer);
      }
      if (r.type === "options" && r.options.videos.length + r.options.sounds.length) return show(r.options);
      const retry = button("Try again", `Read ${file} again`);
      retry.addEventListener("click", () => void load());
      const text = make("p", r.type === "options" ? "Nothing can be saved from this link." : describe(r));
      body.replaceChildren(text, ...(r.type === "error" ? [retry] : []));
    };
    void load();
    return li;
  }));
}
