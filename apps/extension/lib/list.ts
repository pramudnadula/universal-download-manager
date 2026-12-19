import { describe, kindOf, type Reply } from "./protocol";

export interface Actions {
  inspect(url: string): Promise<Reply>;
  add(url: string, height?: number): Promise<Reply>;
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

/** Shows links with a Download button. Streams first ask which quality to take. */
export function showLinks(list: HTMLElement, note: HTMLElement, urls: string[], act: Actions) {
  list.replaceChildren(...urls.map((url) => {
    const li = document.createElement("li"), name = document.createElement("span"), choices = document.createElement("div");
    const stream = kindOf(url) !== "file";
    name.textContent = nameOf(url); name.title = url;
    const start = button("Download", `Download ${nameOf(url)}`);
    const add = async (from: HTMLButtonElement, height?: number) => {
      from.disabled = true;
      note.textContent = "Sending to the app";
      const r = await act.add(url, height);
      note.textContent = describe(r);
      from.disabled = r.type === "accepted";
    };
    start.addEventListener("click", async () => {
      if (!stream) return add(start);
      start.disabled = true;
      note.textContent = "Reading the qualities";
      const r = await act.inspect(url);
      // An older app does not know this question. It picks the quality itself.
      if (r.type === "error" && r.code === "bad_request") return add(start);
      if (r.type !== "qualities") { note.textContent = describe(r); start.disabled = false; return; }
      if (r.heights.length < 2) return add(start);
      note.textContent = "Choose a quality.";
      const all = r.heights.map((h) => {
        const b = button(`${h}p`, `Download ${nameOf(url)} in ${h}p`);
        b.addEventListener("click", () => void add(b, h));
        return b;
      });
      choices.replaceChildren(...all);
      all[0]!.focus();
    });
    choices.className = "choices";
    choices.append(start);
    li.append(name, choices);
    return li;
  }));
}
