// Stands between the browser and the app's real connection program. It writes
// down every message. The real app refuses addresses on this computer, so for
// those two answers only, it replies as it would for a public website.
import { spawn } from "node:child_process";
import { appendFileSync } from "node:fs";

const real = spawn(process.env.UDM_HOST, process.argv.slice(2), { stdio: ["pipe", "pipe", "ignore"] });
const each = (stream, f) => {
  let b = Buffer.alloc(0);
  stream.on("data", (d) => {
    for (b = Buffer.concat([b, d]); b.length >= 4 && b.length >= 4 + b.readUInt32LE(0);) {
      const n = 4 + b.readUInt32LE(0), m = JSON.parse(b.subarray(4, n));
      b = b.subarray(n); f(m);
    }
  });
};
const put = (stream, m) => { const j = Buffer.from(JSON.stringify(m)), h = Buffer.alloc(4); h.writeUInt32LE(j.length); stream.write(Buffer.concat([h, j])); };
const asked = new Map();
each(process.stdin, (m) => { asked.set(m.requestId, m); put(real.stdin, m); });
each(real.stdout, (r) => {
  const m = asked.get(r.requestId) ?? {}, { v, requestId } = r;
  appendFileSync(process.env.UDM_LOG, `${JSON.stringify({ m, r })}\n`);
  const local = r.verdict?.reason === "private_address" || r.code === "unreachable";
  if (local && m.type === "inspect") r = { v, requestId, type: "qualities", heights: [360, 180] };
  if (local && m.type === "propose") r = { v, requestId, type: "accepted", id: "0" };
  put(process.stdout, r);
});
process.stdin.on("end", () => { real.kill(); process.exit(); });
