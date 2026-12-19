import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type State =
  | "checking" | "queued" | "running" | "paused" | "processing" | "completed" | "failed" | "cancelled";

export interface Download {
  id: string; name: string; kind: "file" | "hls" | "dash" | "site"; state: State; site: string; folder: string; path: string;
  total: number | null; received: number; errorCode: string | null; errorDetail: string | null; priority: number;
  createdAt: number; finishedAt: number | null; scheduleId: number | null; revision: number;
}
export interface Progress { id: string; received: number; total: number | null; bytesPerSecond: number }
export interface Verdict { decision: "allowed" | "needs_confirmation" | "refused"; reason: string; message: string }
export type Added = { result: "accepted"; id: string } | { result: "not_allowed"; verdict: Verdict }
  | { result: "duplicate"; id: string; name: string; finished: boolean };
export interface SiteInfo {
  site: string; name: string; drm: boolean; message: string; title: string | null; author: string | null; seconds: number | null;
  thumbnail: string | null; official: { label: string; url: string } | null;
  lookupText: string; officialWay: string | null;
}
/** One thing that a stream offers. */
export interface Choice {
  id: string; height: number | null; fps: number | null; format: string; codec: string | null; size: number | null; exact: boolean;
  language: string | null; name: string | null;
}
export type Options =
  | { result: "found"; videos: Choice[]; sounds: Choice[]; subtitles: Choice[]; seconds: number | null; ffmpegMissing: boolean }
  | { result: "not_allowed"; verdict: Verdict };
/** Sound without a video means: only the sound. */
export interface Pick { video?: string; sound?: string; subtitle?: string }
export interface Settings {
  maxActive: number; connections: number; speedLimitBps: number; blockedHosts: string[]; verifyLibrary: boolean; maxHeight: number | null;
}
export interface Destination { id: number; label: string; path: string; isDefault: boolean }
export interface LibraryItem {
  id: number; path: string; sizeBytes: number; mediaKind: string; title: string | null; category: string | null;
  missing: boolean; addedAt: number;
}
export interface Schedule {
  id: number; name: string; daysMask: number; startMinute: number; endMinute: number; speedLimitBps: number | null; enabled: boolean;
}
export interface CategoryRule { category: string; destinationId: number | null; field: string; pattern: string }
export interface Extension { browser: string; extensionId: string; ours: boolean }
export interface BrowserState {
  available: boolean; browsers: { name: string; connected: boolean; withChrome: boolean }[]; waiting: Extension[]; approved: Extension[];
}
export interface RulesInfo { id: string; name: string; version: number; sites: string[]; publisherKey: string; enabled: boolean }
/** yt-dlp, the separate program that saves videos from websites. */
export interface Tools { available: boolean; on: boolean; installing: boolean; version: string | null; ffmpeg: boolean; sites: string[]; hosts: string[] }
export type DataClass = "error_code" | "filename" | "host";
export interface Assistant { id: number; kind: "local" | "remote"; name: string; endpoint: string | null; model: string; allowed: string[] }
export interface NewAssistant { kind: "local" | "remote"; model: string; endpoint: string | null; apiKey: string | null }
export type Help =
  | { status: "ok"; suggestion: string } | { status: "consent_required"; missing: DataClass } | { status: "off" }
  | { status: "failed"; message: string };
export type AppEvent =
  | { type: "changed"; data: Download }
  | { type: "removed"; data: string }
  | { type: "progress"; data: Progress[] };
export interface AddOptions {
  destinationId?: number | null; name?: string | null; privateAddressConfirmed?: boolean; startPaused?: boolean; scheduleId?: number | null;
  pick?: Pick | null; allowDuplicate?: boolean;
}

export const api = {
  list: () => invoke<Download[]>("list_downloads"),
  add: (url: string, options: AddOptions) => invoke<Added>("add_download", { candidate: { url, kind: "file" }, options }),
  describeSite: (url: string) => invoke<SiteInfo | null>("describe_site", { url }),
  openOfficial: (site: string) => invoke<void>("open_official", { site }),
  options: (url: string, privateConfirmed: boolean) =>
    invoke<Options>("list_options", { candidate: { url, kind: "file" }, privateConfirmed }),
  pause: (id: string) => invoke<void>("pause_download", { id }),
  resume: (id: string) => invoke<void>("resume_download", { id }),
  cancel: (id: string) => invoke<void>("cancel_download", { id }),
  remove: (id: string) => invoke<void>("remove_download", { id }),
  replaceLink: (id: string, url: string, privateConfirmed: boolean) =>
    invoke<Added>("replace_link", { id, url, privateConfirmed }),
  setPriority: (id: string, priority: number) => invoke<void>("set_priority", { id, priority }),
  setSchedule: (id: string, scheduleId: number | null) => invoke<void>("set_download_schedule", { id, scheduleId }),
  open: (id: string) => invoke<void>("open_download", { id }),
  reveal: (id: string) => invoke<void>("reveal_download", { id }),
  openItem: (id: number) => invoke<void>("open_library_item", { id }),
  settings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),
  destinations: () => invoke<Destination[]>("list_destinations"),
  chooseDestination: (makeDefault: boolean) => invoke<number | null>("choose_destination", { makeDefault }),
  library: (search: string) => invoke<LibraryItem[]>("list_library", { search }),
  schedules: () => invoke<Schedule[]>("list_schedules"),
  saveSchedule: (schedule: Schedule) => invoke<number>("save_schedule", { schedule }),
  deleteSchedule: (id: number) => invoke<void>("delete_schedule", { id }),
  rules: () => invoke<CategoryRule[]>("list_category_rules"),
  saveRules: (rules: CategoryRule[]) => invoke<void>("save_category_rules", { rules }),
  browsers: () => invoke<BrowserState>("browser_state"),
  connectBrowser: (name: string) => invoke<void>("connect_browser", { name }),
  disconnectBrowser: (name: string) => invoke<void>("disconnect_browser", { name }),
  decide: ({ browser, extensionId }: Extension, approve: boolean) =>
    invoke<void>("decide_extension", { client: { browser, extensionId }, approve }),
  revoke: ({ browser, extensionId }: Extension) => invoke<void>("revoke_extension", { client: { browser, extensionId } }),
  siteRules: () => invoke<RulesInfo[]>("list_rules"),
  chooseRules: () => invoke<RulesInfo | null>("choose_rules"),
  installRules: (agree: boolean) => invoke<void>("install_rules", { agree }),
  enableRules: (id: string, on: boolean) => invoke<void>("enable_rules", { id, on }),
  removeRules: (id: string) => invoke<void>("remove_rules", { id }),
  tools: () => invoke<Tools>("website_tools"),
  turnTools: (on: boolean) => invoke<Tools>("turn_website_tools", { on }),
  updateTools: () => invoke<Tools>("update_website_tools"),
  assistant: () => invoke<Assistant | null>("get_assistant"),
  setAssistant: (provider: NewAssistant) => invoke<void>("set_assistant", { provider }),
  removeAssistant: () => invoke<void>("remove_assistant"),
  allowData: (className: DataClass, allowed: boolean) => invoke<void>("allow_assistant_data", { class: className, allowed }),
  explain: (id: string) => invoke<Help>("explain_failure", { id }),
  suggestName: (name: string) => invoke<Help>("suggest_name", { name }),
  onLink: (f: () => void) => listen("udm-link", f),
  onEvent: (f: (e: AppEvent) => void) => listen<AppEvent>("udm", (e) => f(e.payload)),
  onReload: (f: () => void) => listen("udm-reload", f),
};

export const messageOf = (e: unknown) =>
  typeof e === "object" && e && "message" in e ? String(e.message) : String(e);
