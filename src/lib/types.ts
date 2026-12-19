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

/** The four top-level views; typed input and Tab cycle through them. */
export type View = "search" | "history" | "notes" | "skills";

/** A short success/error notice shown above the list. */
export interface Feedback {
  kind: "error" | "info";
  text: string;
}

/** One action offered for the selected row (Ctrl+K menu). */
export interface ActionItem {
  id: string;
  label: string;
  hint?: string;
  danger?: boolean;
  run: () => void | Promise<void>;
}

export interface ClipboardSettings {
  enabled: boolean;
  history: boolean;
  defaultView: DefaultView;
  pasteOnEnter: boolean;
  limit: number;
  /** Unpinned images kept; the oldest are dropped first, before text. */
  imageLimit: number;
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
  revision: number;
  hotkey: string;
  entries: LauncherEntry[];
  clipboard: ClipboardSettings;
  directHotkeys: DirectHotkeys;
}

export interface ConfigBackupList {
  /** Current launcher revision when this list was read (not a backup's revision). */
  revision: number;
  backups: { id: string; revision: number; createdAt: number }[];
}

export interface RestoreConfigBackup {
  id: string;
  expectedRevision: number;
}

export interface DataInfo {
  portable: boolean;
  portableWarning: boolean;
  configDir: string;
  portableDir: string;
  dataDir: string;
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

export interface ClipboardSnapshot {
  revision: number;
  items: ClipItem[];
}

export interface ClipboardView extends ClipboardSnapshot {
  settings: ClipboardSettings;
  /** Folder holding clipboard.json / clipboard-images, shown in settings. */
  path: string;
  /** 96px row thumbnails as data URLs, keyed by item id. */
  thumbs: Record<string, string>;
  /** File names of the full-size pictures, read on demand by the overlay. */
  imageFiles: Record<string, string>;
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
  markdownWarning: string | null;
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
  /** Category id from the sheet's layout ("c1", "docs", "other", …). */
  category: string;
  /** Card title: the Chinese command word, or empty when the layout has none
   * (the sheet then shows the folder name). */
  tag: string;
  /** One-line summary for the column. */
  short: string;
  /** Longer sentence for the expanded sheet. */
  detail: string;
  /** Extra search aliases (e.g. Chinese command words). */
  aliases?: string[];
  /** Passive or merged skill: folded out of default active browsing, still searchable. */
  passive?: boolean;
  /** Slash command that actually invokes this skill ("grill-me" for
   * "grilling"); empty for passive-only skills with no `/name` of their own. */
  slash: string;
  /** Sort key inside the category; lower comes first. */
  order: number;
}

export interface SkillRoot {
  path: string;
  label: string;
}

/** One board column: a coloured heading with its skills. */
export interface SkillCategory {
  id: string;
  title: string;
  /** Accent of the column's rule and title. */
  color: string;
  /** Tinted background of the count badge. */
  background: string;
}

export interface SkillsView {
  skills: SkillItem[];
  /** Folders that exist on this machine. */
  roots: SkillRoot[];
  /** Board columns, in display order. */
  categories: SkillCategory[];
  /** The hand-editable `skills-layout.json`, for "编辑分类". */
  layoutPath: string;
}

// ----- web search fallback ------------------------------------------------

/** Which program opens folders and files (system association or Arke). */
export type FolderOpener = "system" | "arke";

export interface AppSettings {
  folderOpener: FolderOpener;
  /** Path fragments filtered from Everything results; null/undefined = built-in list. */
  everythingExempt?: string[] | null;
}

export interface AppSettingsView {
  settings: AppSettings;
  /** Arke is installed, so the switch is worth offering. */
  arkeInstalled: boolean;
}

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

// ----- QR codes -------------------------------------------------------------

export type QrEcc = "l" | "m";

/** A generated QR code: the matrix (row-major "0"/"1") and its metadata. */
export interface QrResult {
  /** Modules per side (no quiet zone). */
  size: number;
  /** QR version 1..40. */
  version: number;
  ecc: QrEcc;
  /** `size * size` digits, row-major, "1" = dark. */
  modules: string;
  /** UTF-8 byte length of the encoded text. */
  bytes: number;
  /** The text actually encoded (note snippets expanded). */
  text: string;
}

// ----- Everything bridge ----------------------------------------------------

/** One file hit from Everything's es.exe. */
export interface FileHit {
  path: string;
  name: string;
  /** Bytes; 0 when unknown. */
  size: number;
  /** Unix milliseconds; 0 when unknown. */
  modified: number;
}
