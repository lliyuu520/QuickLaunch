import type {
  AppSettings,
  AppSettingsView,
  ClipboardAction,
  ClipboardSettings,
  ClipboardView,
  ClipboardSnapshot,
  ConfigBackupList,
  DataInfo,
  EntryActionId,
  FileHit,
  IconResult,
  LauncherConfig,
  LoadResult,
  NoteDraft,
  NoteItem,
  NotesView,
  PickedPath,
  QrResult,
  RestoreConfigBackup,
  SearchFallback,
  SearchFallbackView,
  SkillsView,
  ShowMode,
  SystemCommandId,
} from "./types";

import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import { toError } from "./errors";

/** Rejections become `Error`s (keeping Tauri's message) so the console does not
 * warn "This is not an Error instance" on every failed command. */
function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  return tauriInvoke<T>(command, args).catch((error: unknown) => Promise.reject(toError(error)));
}

export interface HotkeyStatus {
  configured: string;
  error: string | null;
  fallback: string | null;
}

export const api = {
  loadConfig: () => call<LoadResult>("load_config"),
  saveConfig: (config: LauncherConfig) =>
    call<LauncherConfig>("save_config", { config }),
  launchEntry: (id: string) => call<void>("launch_entry", { id }),
  loadIcons: (ids?: string[]) => call<IconResult[]>("load_icons", { ids }),
  resetConfig: () => call<LauncherConfig>("reset_config"),
  hideWindow: () => call<void>("hide_window"),
  /** Grows or shrinks the window to suit the view on screen. */
  setViewHeight: (view: ShowMode, generation: number) => call<void>("set_view_height", { view, generation }),
  setPanelOpen: (open: boolean) => call<void>("set_panel_open", { open }),
  setInteracting: (active: boolean) => call<void>("set_interacting", { active }),
  autostartStatus: () => call<{ enabled: boolean }>("autostart_status"),
  systemTheme: () => call<"light" | "dark">("system_theme"),
  hotkeyStatus: () => call<HotkeyStatus>("hotkey_status"),
  setAutostart: (enabled: boolean) => call<boolean>("set_autostart", { enabled }),
  pickPath: (kind: "file" | "folder", title?: string) =>
    call<PickedPath | null>("pick_path", { kind, title }),
  clipboardView: (includeImages: boolean, withCurrent: boolean) =>
    call<ClipboardView>("clipboard_view", { includeImages, withCurrent }),
  clipboardCurrent: (id: string, sequence?: number) =>
    call<[number, boolean] | null>("clipboard_current", { id, sequence }),
  clipThumbnail: (id: string) => call<string>("clip_thumbnail", { id }),
  /** Reads one history picture as a data URL: the row thumbnail by default,
   * the full-size original for the overlay. */
  clipImageFile: (name: string, full: boolean) => call<string>("clip_image_file", { name, full }),
  setClipboardHistory: (enabled: boolean) =>
    call<ClipboardSettings>("set_clipboard_history", { enabled }),
  setClipboardPaused: (paused: boolean) =>
    call<void>("set_clipboard_paused", { paused }),
  /** The user's 5-minute pause; returns the seconds left. */
  setClipboardPrivacyPause: (paused: boolean) =>
    call<number>("set_clipboard_privacy_pause", { paused }),
  toggleClipPin: (id: string) => call<ClipboardSnapshot>("toggle_clip_pin", { id, withRevision: true }),
  deleteClip: (id: string) => call<ClipboardSnapshot>("delete_clip", { id, withRevision: true }),
  clearClips: () => call<ClipboardSnapshot>("clear_clip_history", { withRevision: true }),
  copyClip: (id: string) => call<string>("copy_clip", { id }),
  pasteClip: (id: string) => call<string>("paste_clip", { id }),
  /** Puts `text` on the clipboard and pastes it into the previous window. */
  pasteText: (text: string) => call<void>("paste_text", { text }),
  clipboardActions: (id: string) => call<ClipboardAction[]>("clipboard_actions", { id }),
  /** Explorer opens at the first existing file of a file-copy row. */
  revealClipFiles: (id: string) => call<void>("reveal_clip_files", { id }),
  /** Re-scans the Start Menu and friends, ignoring the cache. */
  rescanEntries: () => call<number>("rescan_entries"),
  // ----- notes -----
  notesView: () => call<NotesView>("notes_view"),
  upsertNote: (draft: NoteDraft) => call<NoteItem>("upsert_note", { draft }),
  toggleNotePin: (id: string) => call<NoteItem>("toggle_note_pin", { id }),
  deleteNote: (id: string) => call<void>("delete_note", { id }),
  copyNote: (id: string) => call<NoteItem>("copy_note", { id }),
  pasteNote: (id: string) => call<NoteItem>("paste_note", { id }),
  /** `n <text>`: stores the text as a new note. */
  captureNote: (text: string) => call<NoteItem>("capture_note", { text }),
  clipToNote: (id: string) => call<NoteItem>("clip_to_note", { id }),
  toggleNoteCheckbox: (id: string, line: number) =>
    call<NoteItem>("toggle_note_checkbox", { id, line }),
  // ----- secondary actions -----
  advancedLaunch: (id: string, action: EntryActionId) =>
    call<void>("advanced_launch", { id, action }),
  /** Clipboard text that is a URL or a folder: open it. */
  openClipTarget: (action: "open-url" | "reveal", target: string) =>
    call<void>("open_clip_target", { action, target }),
  runSystemCommand: (id: SystemCommandId) => call<void>("run_system_command", { id }),
  // ----- skills -----
  skillsView: (force = false) => call<SkillsView>("skills_view", { force }),
  openSkill: (path: string) => call<void>("open_skill", { path }),
  /** Opens (creating first) the hand-editable category file. */
  openSkillLayout: () => call<string>("open_skill_layout"),
  // ----- data / portable -----
  dataInfo: () => call<DataInfo>("data_info"),
  listConfigBackups: () => call<ConfigBackupList>("list_config_backups"),
  restoreConfigBackup: ({ id, expectedRevision }: RestoreConfigBackup) =>
    call<LauncherConfig>("restore_config_backup", { id, expectedRevision }),
  /** Portable mode: start the exe next to this one and exit. */
  restartApp: () => call<void>("restart_app"),
  // ----- web search fallback -----
  searchFallback: () => call<SearchFallbackView>("search_fallback"),
  setSearchFallback: (settings: SearchFallback) =>
    call<SearchFallback>("set_search_fallback", { settings }),
  webSearch: (query: string) => call<void>("web_search", { query }),
  // ----- Everything bridge -----
  /** Full-disk file search through es.exe; null when Everything is not usable. */
  everythingSearch: (query: string) => call<FileHit[] | null>("everything_search", { query }),
  /** Opens a file hit with its default program. */
  openFile: (path: string) => call<void>("open_file", { path }),
  // ----- QR codes -----
  buildQr: (text: string) => call<QrResult>("build_qr", { text }),
  /** A note's QR: snippets expanded on the backend, like copying the note. */
  buildNoteQr: (noteId: string) => call<QrResult>("build_note_qr", { noteId }),
  /** Copies the QR source text (does not record it in history). */
  copyQrText: (text: string) => call<void>("copy_qr_text", { text }),
  /** Puts the QR image on the clipboard (does not record it in history). */
  copyQrImage: (text: string) => call<void>("copy_qr_image", { text }),
  /** Native save dialog; null when the user cancels. */
  saveQrPng: (text: string) => call<string | null>("save_qr_png", { text }),
  // ----- folder opener (Explorer or Arke) -----
  appSettings: () => call<AppSettingsView>("app_settings"),
  setAppSettings: (settings: AppSettings) =>
    call<AppSettingsView>("set_app_settings", { settings }),
  log: (message: string, fields: Record<string, unknown> = {}) =>
    call<void>("log_event", { message, fields }).catch(() => undefined),
};

type ConfigReport = Pick<LoadResult, "config" | "error" | "warnings">;

/** Events and IPC replies describe the same commit. Publish its config and error
 * state together, and invalidate disk reads that predate the commit. */
export class ConfigReceipts {
  private readId = 0;
  private revision = -1;

  constructor(private readonly apply: (report: ConfigReport) => void) {}

  async read(load: () => Promise<LoadResult>) {
    const id = ++this.readId;
    const report = await load();
    if (id !== this.readId || (!report.error && report.config.revision < this.revision)) return;
    if (!report.error) this.revision = report.config.revision;
    this.apply(report);
  }

  commit(config: LauncherConfig) {
    if (config.revision <= this.revision) return false;
    ++this.readId;
    this.revision = config.revision;
    this.apply({ config, error: null, warnings: [] });
    return true;
  }
}

if (import.meta.vitest) {
  const { it, expect } = import.meta.vitest;
  it("a config-changed event clears the broken report; an older restore reply or load cannot bring it back", async () => {
    const config = (revision: number): LauncherConfig => ({
      schemaVersion: 1, revision, hotkey: "Alt+Space", entries: [],
      directHotkeys: { history: "", notes: "", skills: "" },
      clipboard: { enabled: true, history: false, defaultView: "search", pasteOnEnter: false,
        limit: 20, imageLimit: 2, retentionDays: 0, ignoredApps: [] },
    });
    const broken = { config: config(0), error: "配置损坏", warnings: [], path: "fixture" };
    const reports: Pick<LoadResult, "config" | "error" | "warnings">[] = [];
    const receipts = new ConfigReceipts((report: Pick<LoadResult, "config" | "error" | "warnings">) => reports.push(report));
    await receipts.read(async () => broken);
    let finish!: (report: LoadResult) => void;
    const lateRead = receipts.read(() => new Promise<LoadResult>((resolve) => { finish = resolve; }));
    receipts.commit(config(8));
    expect(reports.at(-1)).toMatchObject({ config: { revision: 8 }, error: null });
    receipts.commit(config(9));
    receipts.commit(config(8));
    finish(broken);
    await lateRead;
    expect(reports.map(({ config, error }) => [config.revision, error])).toEqual([[0, "配置损坏"], [8, null], [9, null]]);
  });
}
