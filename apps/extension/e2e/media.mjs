// Makes the test videos: moving test patterns with tones, so nothing is copied.
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, renameSync, rmSync } from "node:fs";

const x264 = ["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-g", "25", "-keyint_min", "25", "-sc_threshold", "0"];
const input = (seconds, tone, size = "640x360") =>
  ["-f", "lavfi", "-i", `testsrc2=size=${size}:rate=25:duration=${seconds}`, "-f", "lavfi", "-i", `sine=frequency=${tone}:duration=${seconds}`];

export function makeMedia(folder) {
  if (existsSync(folder)) return;
  const work = `${folder}.new`;
  rmSync(work, { recursive: true, force: true });
  mkdirSync(work, { recursive: true });
  const ffmpeg = (...args) => execFileSync("ffmpeg", ["-hide_banner", "-loglevel", "error", "-y", ...args], { cwd: work, stdio: ["ignore", "ignore", "inherit"] });
  ffmpeg(...input(12, 440), ...x264, "-c:a", "aac", "-movflags", "+faststart", "v.mp4");
  ffmpeg(...input(6, 550, "320x180"), "-c:v", "libvpx", "-deadline", "realtime", "-c:a", "libopus", "v.webm");
  // `a` and `b` are different videos, each with two qualities.
  for (const [name, seconds, tone] of [["a", 12, 440], ["b", 20, 660]]) {
    mkdirSync(`${work}/${name}`);
    ffmpeg(...input(seconds, tone), "-filter_complex", "[0:v]split[x][y];[x]scale=640:360[x1];[y]scale=320:180[y1]", "-map", "[x1]", "-map", "1:a", "-map", "[y1]", "-map", "1:a",
      ...x264, "-b:v:0", "900k", "-b:v:1", "300k", "-c:a", "aac", "-f", "hls", "-hls_time", "2", "-hls_playlist_type", "vod",
      "-master_pl_name", "master.m3u8", "-var_stream_map", "v:0,a:0 v:1,a:1", `${name}/q%v.m3u8`);
  }
  mkdirSync(`${work}/d`);
  ffmpeg(...input(12, 880), "-map", "0:v", "-map", "0:v", "-map", "1:a", ...x264, "-s:v:0", "640x360", "-s:v:1", "320x180", "-c:a", "aac", "-f", "dash", "-seg_duration", "2",
    "-adaptation_sets", "id=0,streams=v id=1,streams=a", "d/manifest.mpd");
  // Pieces named .mp4, as some websites do.
  mkdirSync(`${work}/p`);
  ffmpeg(...input(8, 770), ...x264, "-c:a", "aac", "-f", "hls", "-hls_time", "2", "-hls_segment_type", "fmp4", "-hls_fmp4_init_filename", "init.mp4", "-hls_segment_filename", "p/%d.mp4", "p/list.m3u8");
  renameSync(work, folder);
}
