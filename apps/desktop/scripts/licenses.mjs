// Collects the licence texts of all libraries that are part of the app.
// Usage: node licenses.mjs OUTPUT [TARGET]. Run after `npm ci` in both app folders.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "../../..");
const run = (cmd, args) => execFileSync(cmd, args, { cwd: root, maxBuffer: 1 << 28, stdio: ["ignore", "pipe", "inherit"] }).toString();
const target = process.argv[3] ?? run("rustc", ["-vV"]).match(/^host: (.+)$/m)[1];
const meta = JSON.parse(run("cargo", ["metadata", "--format-version", "1", "--locked", "--filter-platform", target]));
const packages = new Map(meta.packages.map((p) => [p.id, p]));
const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));

const used = new Set(), open = meta.packages.filter((p) => ["udm-desktop", "udm-link"].includes(p.name)).map((p) => p.id);
while (open.length) {
  const id = open.pop();
  if (used.has(id)) continue;
  used.add(id);
  for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) open.push(d.pkg);
}
const all = [...used].map((id) => packages.get(id)).filter((p) => p.source)
  .map((p) => ({ name: p.name, version: p.version, license: p.license, url: p.repository, dir: dirname(p.manifest_path) }));
for (const [app, names] of [["desktop", ["react", "react-dom", "scheduler", "@tauri-apps/api"]], ["extension", ["wxt", "@wxt-dev/browser"]]]) {
  for (const name of names) {
    const dir = join(root, "apps", app, "node_modules", name);
    const p = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
    all.push({ name, version: p.version, license: p.license, url: p.repository?.url ?? p.repository, dir });
  }
}
all.sort((a, b) => a.name.localeCompare(b.name));
const texts = new Map();
let list = "";
for (const p of all) {
  list += `${p.name} ${p.version}: ${p.license ?? "see its licence text"}${p.url ? ` (${p.url})` : ""}\n`;
  for (const f of existsSync(p.dir) ? readdirSync(p.dir, { withFileTypes: true }) : []) {
    if (!f.isFile() || !/^(licen[cs]e|copying|notice|copyright)/i.test(f.name)) continue;
    const text = readFileSync(join(p.dir, f.name), "utf8").replace(/\r/g, "").trim();
    texts.set(text, [...(texts.get(text) ?? []), `${p.name} ${p.version}`]);
  }
}
const line = "=".repeat(78);
writeFileSync(process.argv[2], `Libraries that are part of Universal Download Manager\n\n${list}` +
  [...texts].map(([t, who]) => `\n${line}\n${who.join(", ")}\n${line}\n\n${t}\n`).join(""));
console.log(`${all.length} libraries, ${texts.size} licence texts`);
