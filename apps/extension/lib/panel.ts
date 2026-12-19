import type { Fact } from "./facts";
import { length } from "./protocol";

export interface Panel {
  title?: string; author?: string; seconds?: number; picture?: string; state: string; text?: string; facts?: Fact[];
  link?: { label: string; url: string };
}

/** Shows what was found on the page. All text may come from websites. */
export function showPanel(box: HTMLElement, p: Panel, open: (url: string) => void) {
  const make = (tag: string, className: string, text?: string) => {
    const e = document.createElement(tag);
    e.className = className; e.textContent = text ?? "";
    return e;
  };
  const parts: HTMLElement[] = [];
  if (p.picture) {
    const img = document.createElement("img");
    img.alt = ""; img.referrerPolicy = "no-referrer"; img.src = p.picture;
    img.addEventListener("error", () => img.remove());
    parts.push(img);
  }
  if (p.title) parts.push(make("strong", "title", p.title));
  const about = [p.author, p.seconds && length(p.seconds)].filter(Boolean).join(" \u00b7 ");
  if (about) parts.push(make("span", "about", about));
  parts.push(make("span", "state", p.state));
  if (p.facts) {
    const list = make("dl", "facts");
    for (const f of p.facts) list.append(make("dt", "", f.name), make("dd", "", f.text));
    parts.push(list);
  }
  if (p.text) parts.push(make("p", "", p.text));
  if (p.link) {
    const { label, url } = p.link, b = document.createElement("button");
    b.type = "button"; b.textContent = label;
    b.addEventListener("click", () => open(url));
    parts.push(b);
  }
  box.replaceChildren(...parts);
  box.hidden = false;
}
