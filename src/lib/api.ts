import { invoke } from "@tauri-apps/api/core";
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

export interface HotkeyStatus {
  configured: string;
  error: string | null;
  fallback: string | null;
}

export const api = {
  loadConfig: () => invoke<LoadResult>("load_config"),
  saveConfig: (config: LauncherConfig) =>
    invoke<LauncherConfig>("save_config", { config }),
  launchEntry: (id: string) => invoke<void>("launch_entry", { id }),
  loadIcons: () => invoke<IconResult[]>("load_icons"),
  resetConfig: () => invoke<LauncherConfig>("reset_config"),
  hideWindow: () => invoke<void>("hide_window"),
  setPanelOpen: (open: boolean) => invoke<void>("set_panel_open", { open }),
  setInteracting: (active: boolean) => invoke<void>("set_interacting", { active }),
  autostartStatus: () => invoke<{ enabled: boolean }>("autostart_status"),
  systemTheme: () => invoke<"light" | "dark">("system_theme"),
  hotkeyStatus: () => invoke<HotkeyStatus>("hotkey_status"),
  setAutostart: (enabled: boolean) => invoke<boolean>("set_autostart", { enabled }),
  pickPath: (kind: "file" | "folder", title?: string) =>
    invoke<PickedPath | null>("pick_path", { kind, title }),
  clipboardView: (includeImages: boolean, withCurrent: boolean) =>
    invoke<ClipboardView>("clipboard_view", { includeImages, withCurrent }),
  setClipboardHistory: (enabled: boolean) =>
    invoke<ClipboardSettings>("set_clipboard_history", { enabled }),
  setClipboardPaused: (paused: boolean) =>
    invoke<void>("set_clipboard_paused", { paused }),
  /** The user's 5-minute pause; returns the seconds left. */
  setClipboardPrivacyPause: (paused: boolean) =>
    invoke<number>("set_clipboard_privacy_pause", { paused }),
  toggleClipPin: (id: string) => invoke<ClipItem[]>("toggle_clip_pin", { id }),
  deleteClip: (id: string) => invoke<ClipItem[]>("delete_clip", { id }),
  clearClips: () => invoke<ClipItem[]>("clear_clip_history"),
  copyClip: (id: string) => invoke<string>("copy_clip", { id }),
  pasteClip: (id: string) => invoke<string>("paste_clip", { id }),
  /** Puts `text` on the clipboard and pastes it into the previous window. */
  pasteText: (text: string) => invoke<void>("paste_text", { text }),
  clipboardActions: (id: string) => invoke<ClipboardAction[]>("clipboard_actions", { id }),
  /** Explorer opens at the first existing file of a file-copy row. */
  revealClipFiles: (id: string) => invoke<void>("reveal_clip_files", { id }),
  /** Re-scans the Start Menu and friends, ignoring the cache. */
  rescanEntries: () => invoke<number>("rescan_entries"),
  // ----- notes -----
  notesView: () => invoke<NotesView>("notes_view"),
  upsertNote: (draft: NoteDraft) => invoke<NoteItem>("upsert_note", { draft }),
  toggleNotePin: (id: string) => invoke<NoteItem>("toggle_note_pin", { id }),
  deleteNote: (id: string) => invoke<void>("delete_note", { id }),
  copyNote: (id: string) => invoke<NoteItem>("copy_note", { id }),
  pasteNote: (id: string) => invoke<NoteItem>("paste_note", { id }),
  /** `n <text>`: stores the text as a new note. */
  captureNote: (text: string) => invoke<NoteItem>("capture_note", { text }),
  clipToNote: (id: string) => invoke<NoteItem>("clip_to_note", { id }),
  toggleNoteCheckbox: (id: string, line: number) =>
    invoke<NoteItem>("toggle_note_checkbox", { id, line }),
  // ----- secondary actions -----
  advancedLaunch: (id: string, action: EntryActionId) =>
    invoke<void>("advanced_launch", { id, action }),
  /** Clipboard text that is a URL or a folder: open it. */
  openClipTarget: (action: "open-url" | "reveal", target: string) =>
    invoke<void>("open_clip_target", { action, target }),
  runSystemCommand: (id: SystemCommandId) => invoke<void>("run_system_command", { id }),
  // ----- skills -----
  skillsView: (force = false) => invoke<SkillsView>("skills_view", { force }),
  openSkill: (path: string) => invoke<void>("open_skill", { path }),
  // ----- data / portable -----
  dataInfo: () =>
    invoke<{ portable: boolean; portableWarning: boolean; configDir: string; portableDir: string }>(
      "data_info",
    ),
  /** Portable mode: start the exe next to this one and exit. */
  restartApp: () => invoke<void>("restart_app"),
  // ----- web search fallback -----
  searchFallback: () => invoke<SearchFallbackView>("search_fallback"),
  setSearchFallback: (settings: SearchFallback) =>
    invoke<SearchFallback>("set_search_fallback", { settings }),
  webSearch: (query: string) => invoke<void>("web_search", { query }),
  log: (message: string, fields: Record<string, unknown> = {}) =>
    invoke<void>("log_event", { message, fields }).catch(() => undefined),
};
