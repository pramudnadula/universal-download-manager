import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type State =
  | "checking" | "queued" | "running" | "paused" | "processing" | "completed" | "failed" | "cancelled";

export interface Download {
  id: string; name: string; kind: "file" | "hls" | "dash"; state: State; site: string; folder: string; path: string;
  total: number | null; received: number; errorCode: string | null; errorDetail: string | null; priority: number;
  createdAt: number; finishedAt: number | null; scheduleId: number | null; revision: number;
}
export interface Progress { id: string; received: number; total: number | null; bytesPerSecond: number }
export interface Verdict { decision: "allowed" | "needs_confirmation" | "refused"; reason: string; message: string }
export type Added = { result: "accepted"; id: string } | { result: "not_allowed"; verdict: Verdict };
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
  available: boolean; browsers: { name: string; connected: boolean }[]; waiting: Extension[]; approved: Extension[];
}
export type AppEvent =
  | { type: "changed"; data: Download }
  | { type: "removed"; data: string }
  | { type: "progress"; data: Progress[] };
export interface AddOptions {
  destinationId?: number | null; name?: string | null; privateAddressConfirmed?: boolean; startPaused?: boolean; scheduleId?: number | null;
}

export const api = {
  list: () => invoke<Download[]>("list_downloads"),
  add: (url: string, options: AddOptions) => invoke<Added>("add_download", { candidate: { url, kind: "file" }, options }),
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
  onLink: (f: () => void) => listen("udm-link", f),
  onEvent: (f: (e: AppEvent) => void) => listen<AppEvent>("udm", (e) => f(e.payload)),
  onReload: (f: () => void) => listen("udm-reload", f),
};

export const messageOf = (e: unknown) =>
  typeof e === "object" && e && "message" in e ? String(e.message) : String(e);
