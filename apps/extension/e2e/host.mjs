// Stands between the browser and the app's real connection program, and writes
// down every message. It changes nothing.
import { spawn } from "node:child_process";
import { appendFileSync } from "node:fs";

const real = spawn(process.env.UDM_HOST, process.argv.slice(2), { stdio: ["pipe", "pipe", "ignore"] });
const asked = new Map();
const each = (from, to, f) => {
  let b = Buffer.alloc(0);
  from.on("data", (d) => {
    to.write(d);
    for (b = Buffer.concat([b, d]); b.length >= 4 && b.length >= 4 + b.readUInt32LE(0);) {
      const n = 4 + b.readUInt32LE(0), m = JSON.parse(b.subarray(4, n));
      b = b.subarray(n); f(m);
    }
  });
};
each(process.stdin, real.stdin, (m) => asked.set(m.requestId, m));
each(real.stdout, process.stdout, (r) => appendFileSync(process.env.UDM_LOG, `${JSON.stringify({ m: asked.get(r.requestId) ?? {}, r })}\n`));
process.stdin.on("end", () => { real.kill(); process.exit(); });
