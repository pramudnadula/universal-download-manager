import type { Offer } from "./media";
import { describe, optionText, trackText, type Choice, type Options, type Pick, type Reply } from "./protocol";

export interface Actions {
  options(offer: Offer): Promise<Reply>;
  add(offer: Offer, pick?: Pick, again?: boolean): Promise<Reply>;
}

function nameOf(url: string): string {
  const last = new URL(url).pathname.split("/").pop() || url;
  try { return decodeURIComponent(last); } catch { return last; }
}
function button(text: string, label: string): HTMLButtonElement {
  const b = document.createElement("button");
  b.type = "button"; b.textContent = text; b.setAttribute("aria-label", label);
  return b;
}
/** A list to choose one track from. The first entry changes nothing. */
function tracks(title: string, first: string | undefined, all: Choice[]) {
  const label = document.createElement("label"), select = document.createElement("select");
  if (first !== undefined) select.add(new Option(first, ""));
  all.forEach((c, i) => select.add(new Option(trackText(c) || `${title} ${i + 1}`, c.id)));
  label.append(title, select);
  return { label, value: () => select.value || undefined };
}

/** Shows links with a Download button. Streams first ask which option to take. */
export function showLinks(list: HTMLElement, note: HTMLElement, offers: Offer[], act: Actions) {
  list.replaceChildren(...offers.map((offer) => {
    const { url } = offer, file = nameOf(url);
    const li = document.createElement("li"), name = document.createElement("span"), choices = document.createElement("div");
    name.textContent = file; name.title = url;
    const start = button("Download", `Download ${file}`);
    const add = async (from: HTMLButtonElement, pick?: Pick, again = false) => {
      from.disabled = true;
      note.textContent = "Sending to the app";
      const r = await act.add(offer, pick, again);
      note.textContent = describe(r);
      from.disabled = r.type === "accepted";
      if (again && r.type === "accepted") from.remove();
      if (r.type !== "duplicate") return;
      choices.querySelector("[data-again]")?.remove();
      const more = button("Download again", `Download ${file} again`);
      more.dataset.again = "";
      more.addEventListener("click", () => void add(more, pick, true));
      choices.append(more);
      more.focus();
    };
    const choose = (o: Options) => {
      const sound = o.sounds.length > 1 && o.videos.length ? tracks("Sound", undefined, o.sounds) : undefined;
      const text = o.subtitles.length ? tracks("Subtitles", "None", o.subtitles) : undefined;
      const extra = () => ({ ...(text?.value() && { subtitle: text.value() }) });
      const videos = o.videos.map((c) => {
        const b = button(optionText(c), `Download ${file}: ${optionText(c)}`);
        b.addEventListener("click", () => void add(b, {
          // An older app knows only the height.
          ...(c.id ? { video: c.id } : c.height && { maxHeight: c.height }), ...(sound?.value() && { sound: sound.value() }), ...extra(),
        }));
        return b;
      });
      const sounds = o.sounds.map((c) => {
        const b = button(optionText(c, true), `Download ${file}: ${optionText(c, true)}`);
        b.addEventListener("click", () => void add(b, { sound: c.id }));
        return b;
      });
      choices.replaceChildren(...[sound, text].flatMap((t) => (t ? [t.label] : [])), ...videos, ...sounds);
      (videos[0] ?? sounds[0])?.focus();
    };
    start.addEventListener("click", async () => {
      if (offer.kind === "file") return add(start);
      start.disabled = true;
      note.textContent = "Reading the options";
      const r = await act.options(offer);
      start.disabled = false;
      if (r.type !== "options") { note.textContent = describe(r); return; }
      const o = r.options;
      if (o.videos.length + o.sounds.length < 2 && !o.subtitles.length) return add(start);
      note.textContent = o.ffmpegMissing ? "Choose an option. More are available with FFmpeg." : "Choose an option.";
      choose(o);
    });
    choices.className = "choices";
    choices.append(start);
    li.append(name, choices);
    return li;
  }));
}
