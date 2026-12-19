// Stands between the browser and the app's real connection program. It writes
// down every message. The real app refuses addresses on this computer, so for
// those two answers only, it replies as it would for a public website.
import { spawn } from "node:child_process";
import { appendFileSync, readFileSync } from "node:fs";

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
// Each message starts this program again, so what was added is read back.
const added = new Set(readFileSync(process.env.UDM_LOG, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l).m).filter((m) => m.type === "propose").map((m) => JSON.stringify([m.candidate.url, m.pick])));
each(process.stdin, (m) => { asked.set(m.requestId, m); put(real.stdin, m); });
each(real.stdout, (r) => {
  const m = asked.get(r.requestId) ?? {}, { v, requestId } = r;
  appendFileSync(process.env.UDM_LOG, `${JSON.stringify({ m, r })}\n`);
  const choice = (id, format, more = {}) => ({ id, height: null, fps: null, format, codec: null, size: null, exact: false, language: null, name: null, ...more });
  const local = r.verdict?.reason === "private_address" || r.code === "unreachable";
  if (local && m.type === "options") r = { v, requestId, type: "options", options: { kind: "hls", seconds: 12, ffmpegMissing: false,
    videos: [choice("v0", "mp4", { height: 360, codec: "H.264", size: 2e6 }), choice("v1", "mp4", { height: 180, codec: "H.264", size: 8e5, exact: true })],
    sounds: [choice("s-en", "m4a", { name: "English" }), choice("s-fr", "m4a", { name: "French" })], subtitles: [choice("t-de", "vtt", { language: "de" })] } };
  if (local && m.type === "propose") {
    const same = !m.again && added.has(JSON.stringify([m.candidate.url, m.pick]));
    added.add(JSON.stringify([m.candidate.url, m.pick]));
    r = same ? { v, requestId, type: "duplicate", id: "0", name: "Film.mp4", finished: true } : { v, requestId, type: "accepted", id: "0" };
  }
  put(process.stdout, r);
});
process.stdin.on("end", () => { real.kill(); process.exit(); });
