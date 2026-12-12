import type {
  ClipboardAction,
  ClipboardSettings,
  ClipboardView,
  ClipItem,
  EntryActionId,
  IconResult,
  LauncherConfig,
  LoadResult,
  NoteDraft,
  NoteItem,
  NotesView,
  PickedPath,
  SearchFallback,
  SearchFallbackView,
  SkillsView,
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
  loadIcons: () => call<IconResult[]>("load_icons"),
  resetConfig: () => call<LauncherConfig>("reset_config"),
  hideWindow: () => call<void>("hide_window"),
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
  setClipboardHistory: (enabled: boolean) =>
    call<ClipboardSettings>("set_clipboard_history", { enabled }),
  setClipboardPaused: (paused: boolean) =>
    call<void>("set_clipboard_paused", { paused }),
  /** The user's 5-minute pause; returns the seconds left. */
  setClipboardPrivacyPause: (paused: boolean) =>
    call<number>("set_clipboard_privacy_pause", { paused }),
  toggleClipPin: (id: string) => call<ClipItem[]>("toggle_clip_pin", { id }),
  deleteClip: (id: string) => call<ClipItem[]>("delete_clip", { id }),
  clearClips: () => call<ClipItem[]>("clear_clip_history"),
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
  // ----- data / portable -----
  dataInfo: () =>
    call<{ portable: boolean; portableWarning: boolean; configDir: string; portableDir: string }>(
      "data_info",
    ),
  /** Portable mode: start the exe next to this one and exit. */
  restartApp: () => call<void>("restart_app"),
  // ----- web search fallback -----
  searchFallback: () => call<SearchFallbackView>("search_fallback"),
  setSearchFallback: (settings: SearchFallback) =>
    call<SearchFallback>("set_search_fallback", { settings }),
  webSearch: (query: string) => call<void>("web_search", { query }),
  log: (message: string, fields: Record<string, unknown> = {}) =>
    call<void>("log_event", { message, fields }).catch(() => undefined),
};
