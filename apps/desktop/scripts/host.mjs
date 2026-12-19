// Builds the browser host program and puts it where Tauri's packager looks.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "../../..");
const debug = process.argv.includes("--debug");
const run = (cmd, args) => execFileSync(cmd, args, { cwd: root, stdio: ["ignore", "pipe", "inherit"] }).toString();
// `--target x86_64-apple-darwin` builds for Intel Macs on any Mac.
const at = process.argv.indexOf("--target");
const other = at > 0 ? process.argv[at + 1] : undefined;
const target = other ?? run("rustc", ["-vV"]).match(/^host: (.+)$/m)[1];
run("cargo", ["build", "-p", "udm-link", "--bin", "udm-host", ...(debug ? [] : ["--release"]), ...(other ? ["--target", other] : [])]);
const ext = process.platform === "win32" ? ".exe" : "";
const out = join(root, "apps/desktop/src-tauri/binaries");
mkdirSync(out, { recursive: true });
copyFileSync(join(root, "target", other ?? "", debug ? "debug" : "release", `udm-host${ext}`), join(out, `udm-host-${target}${ext}`));
