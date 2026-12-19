import { useEffect, useState } from "react";
import { api, type LibraryItem } from "./api";
import { bytes } from "./format";
import type { Run } from "./AddForm";

export function Library({ run, finished }: { run: Run; finished: number }) {
  const [search, setSearch] = useState("");
  const [items, setItems] = useState<LibraryItem[] | null>(null);
  useEffect(() => {
    let stale = false;
    const t = setTimeout(() => void run(api.library(search).then((l) => { if (!stale) setItems(l); })), 150);
    return () => { stale = true; clearTimeout(t); };
  }, [search, finished, run]);
  return (
    <>
      <label className="search"><span className="sr">Search files</span>
        <input type="search" placeholder="Search files" value={search} onChange={(e) => setSearch(e.target.value)} /></label>
      {items && !items.length && <p className="empty">{search ? "No files match." : "Finished files appear here."}</p>}
      {!!items?.length && (
        <div className="list"><table>
          <thead><tr><th>Name</th><th>Type</th><th>Category</th><th>Size</th><th>Added</th><th><span className="sr">Actions</span></th></tr></thead>
          <tbody>{items.slice(0, 500).map((i) => (
            <tr key={i.id}>
              <td title={i.path}>{i.title ?? i.path.split(/[\\/]/).pop()}</td>
              <td>{i.mediaKind}</td><td>{i.category ?? "None"}</td><td className="num">{bytes(i.sizeBytes)}</td>
              <td>{new Date(i.addedAt).toLocaleDateString()}</td>
              <td>{i.missing ? "File not found" : <button onClick={() => void run(api.openItem(i.id))}>Open</button>}</td>
            </tr>
          ))}</tbody>
        </table>
        {items.length > 500 && <p className="hint">Showing the newest 500 of {items.length} files. Search to find others.</p>}</div>
      )}
    </>
  );
}
