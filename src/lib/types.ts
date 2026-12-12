export type EntryKind = "program" | "folder" | "file" | "url";

export interface LauncherEntry {
  id: string;
  kind: EntryKind;
  name: string;
  target: string;
  keywords: string[];
  arguments?: string[];
  workingDirectory?: string;
  pinned: boolean;
  useCount: number;
  lastUsedAt?: number;
}

export type DefaultView = "search" | "history";

export interface ClipboardSettings {
  enabled: boolean;
  history: boolean;
  defaultView: DefaultView;
  pasteOnEnter: boolean;
  limit: number;
  /** Days after which an unpinned item is dropped (0 = never). */
  retentionDays: number;
  ignoredApps: string[];
  /** Folder where "存为便签" writes Markdown files; empty keeps notes.json only. */
  notesDir?: string;
}

/** Optional hotkeys that open one view directly; empty means unregistered. */
export interface DirectHotkeys {
  history: string;
  notes: string;
  skills: string;
}

export interface LauncherConfig {
  schemaVersion: 1;
  hotkey: string;
  entries: LauncherEntry[];
  clipboard: ClipboardSettings;
  directHotkeys: DirectHotkeys;
}

export interface LoadResult {
  config: LauncherConfig;
  warnings: string[];
  error: string | null;
  path: string;
}

export interface IconResult {
  id: string;
  icon: string | null;
}

export interface PickedPath {
  path: string;
  isDir: boolean;
}

export const KIND_LABEL: Record<EntryKind, string> = {
  program: "程序",
  folder: "文件夹",
  file: "文件",
  url: "网址",
};

export type ClipKind = "text" | "image";

/** How an image item was obtained; only ever `"clipboard"` today. */
export type ImageSource = "clipboard" | "screen";

export interface ClipItem {
  id: string;
  kind: ClipKind;
  text?: string;
  file?: string;
  contentHash?: string;
  width: number;
  height: number;
  pinned: boolean;
  /** Unix ms. */
  createdAt: number;
  source: string;
  imageSource?: ImageSource;
  /** Files/folders copied in Explorer (CF_HDROP), full paths. */
  files?: string[];
}

export interface ClipboardView {
  settings: ClipboardSettings;
  items: ClipItem[];
  /** Folder holding clipboard.json / clipboard-images, shown in settings. */
  path: string;
  /** PNG data URLs keyed by item id (only when requested). */
  images: Record<string, string>;
  paused: boolean;
  /** Seconds left of the user's "pause recording" (0: not paused). */
  privacyRemaining: number;
  /** The history file was unreadable and has been kept aside as *.broken. */
  broken: boolean;
  /** The clipboard already holds the newest item (false unless asked). */
  current: boolean;
}

/** What the launcher window was opened for. */
export type ShowMode = "search" | "history" | "notes" | "skills";

/** Built-in launcher commands that appear as rows in the launch list. */
export type CommandId = "clipboard" | "notes" | "skills";

export interface BuiltinCommand {
  id: CommandId;
  name: string;
  description: string;
}

// ----- notes ---------------------------------------------------------------

export type NoteColor = "default" | "yellow" | "blue" | "green" | "pink";

export interface NoteItem {
  id: string;
  /** May be empty; the UI then shows the first line of `content`. */
  title: string;
  content: string;
  tags: string[];
  color: NoteColor;
  pinned: boolean;
  createdAt: number;
  updatedAt: number;
}

/** What the editor sends back: no id means "create". */
export interface NoteDraft {
  id?: string;
  title: string;
  content: string;
  tags: string[];
  color?: NoteColor;
}

export interface NotesView {
  notes: NoteItem[];
  /** Where notes.json lives, shown in settings. */
  path: string;
  broken: boolean;
  /** Optional Markdown mirror folder configured in settings. */
  markdownDir: string;
}

// ----- secondary actions ---------------------------------------------------

/** A Ctrl+K action on a launcher row (admin run, reveal in Explorer). */
export type EntryActionId = "run-as-admin" | "reveal";

/** A semantic action on a clipboard text item, computed by the backend. */
export interface ClipboardAction {
  id: "open-url" | "open-folder" | "format-json" | "copy-clean" | "copy-color" | "copy-time";
  /** Colour actions carry the swatch to show. */
  color?: string;
  label: string;
  target?: string;
}

/** Fixed Windows shortcuts offered in the search list. */
export type SystemCommandId =
  | "lock"
  | "sleep"
  | "sign-out"
  | "shutdown"
  | "restart"
  | "empty-recycle-bin"
  | "task-manager"
  | "env-vars"
  | "device-manager"
  | "control-panel"
  | "network"
  | "printers";

// ----- skills cheat sheet -------------------------------------------------

export interface SkillItem {
  /** First letter for the sheet's tabs: A–Z, or "#" for Chinese and digits. */
  letter: string;
  /** Folder name: what `/name` and `skill:name` use. */
  name: string;
  description: string;
  /** Plugin the skill came from (null for user skills). */
  plugin: string | null;
  /** Absolute path of SKILL.md. */
  path: string;
  dir: string;
}

export interface SkillRoot {
  path: string;
  label: string;
}

export interface SkillsView {
  skills: SkillItem[];
  /** Folders that exist on this machine. */
  roots: SkillRoot[];
}

// ----- web search fallback ------------------------------------------------

export type SearchEngine = "bing" | "google" | "baidu" | "ddg" | "custom";

export interface SearchFallback {
  enabled: boolean;
  engine: SearchEngine;
  /** URL with {query}; used for the "custom" engine. */
  template: string;
}

export interface SearchFallbackView {
  settings: SearchFallback;
  engines: [SearchEngine, string][];
}
