import { matchesSkillText } from "./skills";
import type {
  BuiltinCommand,
  FileHit,
  LauncherEntry,
  NoteItem,
  SkillItem,
  SystemCommandId,
} from "./types";
import { compareUsage, type Ranked } from "./search";
import { notePreview, noteTitle } from "./notes";
import { matchesPinyin } from "./pinyin";
import type { CalcResult } from "./calculator";
import { secondaryLines } from "./calculator";

/**
 * The clipboard and the notes are built-in plugins rather than header tabs:
 * they show up in the same list as programs and are ranked with them, so an
 * exact program name still wins.
 */
export const BUILTIN_COMMANDS: BuiltinCommand[] = [
  {
    id: "clipboard",
    name: "剪贴板历史",
    description: "查看、搜索、固定并粘贴最近复制的内容",
  },
  {
    id: "notes",
    name: "快捷便签",
    description: "随手记一条，按标题和正文搜索",
  },
  {
    id: "skills",
    name: "Skills 速查",
    description: "列出本机安装的 Agent Skills，复制或直接粘贴调用词",
  },
];

const CLIPBOARD_KEYWORDS = ["剪贴板", "clipboard", "clip"];
const NOTES_KEYWORDS = ["便签", "笔记", "notes", "note", "memo"];
const SKILLS_KEYWORDS = ["skills", "skill", "技能", "速查"];

/** Score of a built-in for the typed text, on the same tiers as programs. An
 * empty query puts it just above the score 0 that every program gets. */
function commandScore(name: string, rawQuery: string): number | null {
  const query = rawQuery.trim().toLocaleLowerCase();
  if (!query) return 0.5;
  const lower = name.toLocaleLowerCase();
  if (lower === query) return 4;
  if (lower.startsWith(query)) return 3;
  if (lower.includes(query)) return 1;
  return null;
}

function keywordsFor(command: BuiltinCommand): string[] {
  if (command.id === "clipboard") return CLIPBOARD_KEYWORDS;
  return command.id === "notes" ? NOTES_KEYWORDS : SKILLS_KEYWORDS;
}

/** Commands shown for a query: all of them for an empty query, a name or
 * short keyword match otherwise. */
export function visibleCommands(rawQuery: string): BuiltinCommand[] {
  const query = rawQuery.trim().toLocaleLowerCase();
  if (!query) return BUILTIN_COMMANDS;
  return BUILTIN_COMMANDS.filter((command) => {
    if (commandScore(command.name, query) !== null) return true;
    return query.length >= 2 && keywordsFor(command).some((word) => word.includes(query));
  });
}

// ----- fixed Windows commands ----------------------------------------------

export interface SystemCommand {
  id: SystemCommandId;
  name: string;
  description: string;
  keywords: string[];
  /** Offered for an empty query too; the rest need a query. */
  common: boolean;
  /** Ask before running (signs out, sleeps, deletes data). */
  confirm?: string;
}

export const SYSTEM_COMMANDS: SystemCommand[] = [
  {
    id: "lock",
    name: "锁屏",
    description: "立即锁定 Windows",
    keywords: ["lock", "lockscreen", "锁屏"],
    common: true,
  },
  {
    id: "task-manager",
    name: "任务管理器",
    description: "打开任务管理器",
    keywords: ["task", "taskmgr", "任务", "进程"],
    common: true,
  },
  {
    id: "empty-recycle-bin",
    name: "清空回收站",
    description: "永久删除回收站里的内容",
    keywords: ["recycle", "trash", "回收站"],
    common: true,
    confirm: "确定清空回收站？删除后无法恢复。",
  },
  {
    id: "env-vars",
    name: "环境变量",
    description: "打开环境变量设置",
    keywords: ["env", "environment", "path", "环境变量"],
    common: true,
  },
  {
    id: "device-manager",
    name: "设备管理器",
    description: "查看和管理硬件",
    keywords: ["device", "devmgmt", "设备"],
    common: true,
  },
  {
    id: "control-panel",
    name: "控制面板",
    description: "打开旧版控制面板",
    keywords: ["control", "控制面板"],
    common: true,
  },
  {
    id: "network",
    name: "网络连接",
    description: "打开网络适配器设置",
    keywords: ["network", "adapter", "网络", "网卡"],
    common: true,
  },
  {
    id: "printers",
    name: "打印机与扫描仪",
    description: "打开打印机设置",
    keywords: ["printer", "打印"],
    common: true,
  },
  {
    id: "sleep",
    name: "睡眠",
    description: "让电脑进入睡眠",
    keywords: ["sleep", "睡眠", "待机"],
    common: false,
    confirm: "确定让电脑进入睡眠？",
  },
  {
    id: "sign-out",
    name: "注销",
    description: "注销当前用户",
    keywords: ["signout", "logoff", "注销"],
    common: false,
    confirm: "确定注销当前用户？未保存的内容会丢失。",
  },
  {
    id: "shutdown",
    name: "关机",
    description: "立即关机",
    keywords: ["shutdown", "poweroff", "关机"],
    common: false,
    confirm: "确定立即关机？请先保存所有内容。",
  },
  {
    id: "restart",
    name: "重启",
    description: "立即重启",
    keywords: ["restart", "reboot", "重启"],
    common: false,
    confirm: "确定立即重启？请先保存所有内容。",
  },
];

function matchesKeywords(keywords: string[], query: string): boolean {
  return keywords.some((word) => word.toLocaleLowerCase().includes(query));
}

/** System commands matching the query. Without a query only the safe, common
 * ones are listed; the session-ending ones have to be typed. */
export function systemCommandsFor(rawQuery: string): SystemCommand[] {
  const query = rawQuery.trim().toLocaleLowerCase();
  if (!query) return SYSTEM_COMMANDS.filter((command) => command.common);
  return SYSTEM_COMMANDS.filter((command) => systemScore(command, query) !== null);
}

function systemScore(command: SystemCommand, query: string): number | null {
  if (!query) return command.common ? 0.45 : null;
  const name = command.name.toLocaleLowerCase();
  if (name === query) return 3.5;
  if (name.startsWith(query)) return 2.8;
  if (name.includes(query)) return 1.2;
  if (matchesKeywords(command.keywords, query)) return 0.95;
  // Everything lives under "系统" for browsing.
  if (query.length >= 2 && "系统命令".includes(query)) return 0.4;
  return null;
}

// ----- rows ----------------------------------------------------------------

export type ListRow =
  | { type: "command"; command: BuiltinCommand }
  | { type: "note"; note: NoteItem }
  | { type: "skill"; skill: SkillItem }
  | { type: "clip"; clip: RecentClip }
  | { type: "system"; command: SystemCommand }
  | { type: "calc"; result: CalcResult }
  | { type: "quicklink"; label: string; target: string }
  | { type: "qr"; text: string }
  | { type: "file"; hit: FileHit }
  | { type: "search"; query: string }
  | { type: "entry"; entry: LauncherEntry };

/** DOM id of a list cell, used for the textbox's aria-activedescendant. */
export function rowDomId(row: ListRow): string {
  switch (row.type) {
    case "command":
      return `result-command-${row.command.id}`;
    case "note":
      return `result-note-${row.note.id}`;
    case "skill":
      return `result-skill-${encodeURIComponent(row.skill.path)}`;
    case "clip":
      return `result-clip-${row.clip.id}`;
    case "system":
      return `result-system-${row.command.id}`;
    case "calc":
      return "result-calc";
    case "quicklink":
      return "result-quicklink";
    case "qr":
      return "result-qr";
    case "file":
      return `result-file-${encodeURIComponent(row.hit.path)}`;
    case "search":
      return "result-web-search";
    case "entry":
      return `result-${row.entry.id}`;
  }
}

export interface RankedRow {
  row: ListRow;
  score: number;
  keywordIndex: number;
}

/** How a note matched: title on the program tiers, tags and body just below
 * name-contains so a real program with the same word still wins. */
export function noteScore(note: NoteItem, rawQuery: string): number | null {
  const query = rawQuery.trim().toLocaleLowerCase();
  if (!query) return 0.6;
  const words = query.split(/\s+/).filter(Boolean);
  const title = noteTitle(note).toLocaleLowerCase();
  const body = note.content.toLocaleLowerCase();
  const tags = note.tags.join(" ").toLocaleLowerCase();
  const everything = `${title}\n${body}\n${tags}`;
  if (words.every((word) => everything.includes(word))) {
    if (title === query) return 3;
    if (title.startsWith(query)) return 2.5;
    if (title.includes(query)) return 1;
    if (tags.includes(query)) return 0.9;
    return 0.8;
  }
  // "zb" / "zhoubao" for a 周报 note, the same rule programs get.
  return matchesPinyin({ name: noteTitle(note) }, query) ? 0.85 : null;
}

/** A recent clipboard item shown under the launch results (text only). */
export interface RecentClip {
  id: string;
  preview: string;
  source: string;
}

export interface RowSources {
  entries: Ranked<LauncherEntry>[];
  notes?: NoteItem[];
  /** Clipboard rows merged in when at least two characters are typed. */
  clips?: RecentClip[];
  skills?: SkillItem[];
  /** List unqueried notes on top (the "n " prefix). */
  allNotes?: boolean;
  /** List unqueried skills on top (the "s " prefix). */
  allSkills?: boolean;
  /** Inline calculator result, shown above everything. */
  calc?: CalcResult | null;
  /** A quicklink about to be opened with the typed query. */
  quicklink?: { label: string; target: string } | null;
  /** "qr <text>": the text to show as a QR code. */
  qr?: string | null;
  /** Everything hits for "f <word>". */
  files?: FileHit[] | null;
  /** Offer the web-search fallback (no result at all). */
  webSearch?: string | null;
  /** Leave the built-ins and system commands out of the unqueried list: the
   * launch screen starts things, so with nothing typed it lists only programs
   * and files. A query still reaches everything. */
  entriesOnly?: boolean;
}

/** How a skill matched: its name, then its description. */
export function skillScore(skill: SkillItem, rawQuery: string): number | null {
  const query = rawQuery.trim().toLocaleLowerCase();
  if (!query) return 0.65;
  const name = skill.name.toLocaleLowerCase();
  if (matchesSkillText(skill, query)) {
    if (name === query) return 3;
    if (name.startsWith(query)) return 2.5;
    if (name.includes(query)) return 1;
    return 0.85;
  }
  return matchesPinyin({ name: skill.name }, query) ? 0.8 : null;
}

/** Ties: built-ins and system commands first (no usage history), then notes
 * and skills, then programs. Only programs use a usage tiebreaker. */
const TYPE_ORDER = {
  calc: 0,
  quicklink: 0,
  qr: 0,
  file: 2,
  command: 1,
  system: 1,
  skill: 2,
  note: 2,
  entry: 3,
  search: 3,
  clip: 4,
} as const;

/**
 * Commands, system shortcuts, notes and programs in one ranked list.
 */
export function mergeRows(sources: RowSources, rawQuery: string): RankedRow[] {
  const query = rawQuery.trim().toLocaleLowerCase();
  const rows: RankedRow[] = [];

  // The calculator and a pending quicklink sit above every other result.
  if (sources.calc) {
    rows.push({
      row: { type: "calc", result: sources.calc },
      score: 100,
      keywordIndex: 0,
    });
  }
  if (sources.quicklink) {
    rows.push({
      row: { type: "quicklink", label: sources.quicklink.label, target: sources.quicklink.target },
      score: 99,
      keywordIndex: 0,
    });
  }
  if (sources.qr) {
    rows.push({
      row: { type: "qr", text: sources.qr },
      score: 98,
      keywordIndex: 0,
    });
  }
  // Everything hits sit above programs but below the inline commands, keeping
  // Everything's own relevance order.
  for (const hit of sources.files ?? []) {
    rows.push({ row: { type: "file", hit }, score: 2, keywordIndex: 0 });
  }

  // Only the unqueried list is narrowed: typing "锁屏" must still find it.
  if (!sources.entriesOnly || query) {
    for (const command of visibleCommands(rawQuery)) {
      rows.push({
        row: { type: "command", command },
        score: commandScore(command.name, rawQuery) ?? -1,
        keywordIndex: 0,
      });
    }

    for (const command of systemCommandsFor(rawQuery)) {
      const score = systemScore(command, query);
      if (score !== null) rows.push({ row: { type: "system", command }, score, keywordIndex: 0 });
    }
  }

  for (const note of sources.notes ?? []) {
    const score = sources.allNotes && !query ? 1.5 : noteScore(note, rawQuery);
    if (score !== null) rows.push({ row: { type: "note", note }, score, keywordIndex: 0 });
  }

  for (const skill of sources.skills ?? []) {
    const score = sources.allSkills && !query ? 1.5 : skillScore(skill, rawQuery);
    if (score !== null) rows.push({ row: { type: "skill", skill }, score, keywordIndex: 0 });
  }

  for (const ranked of sources.entries) {
    rows.push({
      row: { type: "entry", entry: ranked.item },
      score: ranked.score,
      keywordIndex: ranked.keywordIndex,
    });
  }

  // Recent clipboard text is a bonus row, below real matches.
  for (const clip of sources.clips ?? []) {
    const words = query.split(/\s+/).filter(Boolean);
    const haystack = `${clip.preview} ${clip.source}`.toLocaleLowerCase();
    if (words.length && words.every((word) => haystack.includes(word))) {
      rows.push({ row: { type: "clip", clip }, score: 0.3, keywordIndex: 0 });
    }
  }

  if (sources.webSearch && query) {
    rows.push({ row: { type: "search", query: sources.webSearch }, score: 0.05, keywordIndex: 0 });
  }

  return rows.sort((a, b) => {
    const order = b.score - a.score || TYPE_ORDER[a.row.type] - TYPE_ORDER[b.row.type];
    if (order) return order;
    if (a.row.type === "entry" && b.row.type === "entry") {
      return compareUsage(a.row.entry, b.row.entry) || a.keywordIndex - b.keywordIndex;
    }
    return 0; // Stable sort preserves Everything's relevance order.
  });
}

/** The calculator row's title: the answer, with the bases / time below. */
export function calcRowText(result: CalcResult): { title: string; subtitle: string } {
  return {
    title: result.value,
    subtitle: [result.input, ...secondaryLines(result)].join("  ·  "),
  };
}

/** Text shown as a note row's title/subtitle. */
export function noteRowText(note: NoteItem): { title: string; subtitle: string } {
  return { title: noteTitle(note), subtitle: notePreview(note) };
}

if (import.meta.vitest) {
  const { describe, it, expect } = import.meta.vitest;
  const entry = (id: string, name: string, over: Partial<LauncherEntry> = {}): LauncherEntry => ({
    id,
    kind: "program",
    name,
    target: "C:\\x",
    keywords: [],
    pinned: false,
    useCount: 0,
    ...over,
  });
  const note = (id: string, title: string, over: Partial<NoteItem> = {}): NoteItem => ({
    id,
    title,
    content: "",
    tags: [],
    color: "default",
    pinned: false,
    createdAt: 0,
    updatedAt: 0,
    ...over,
  });

  describe("mergeRows", () => {
    it("orders by score, then type, then program usage regardless of keyword position", () => {
      const entries = [
        { item: entry("rare", "Alpha"), score: 2, keywordIndex: 0 },
        { item: entry("used", "Beta", { useCount: 8 }), score: 2, keywordIndex: 0 },
        { item: entry("pin", "Gamma", { pinned: true }), score: 2, keywordIndex: 1 },
        { item: entry("exact", "Tool"), score: 4, keywordIndex: 0 },
      ];
      const files = ["z.txt", "a.txt"].map((name) => ({ path: name, name, size: 1, modified: 0 }));
      expect(mergeRows({ entries, files }, "tool").map(({ row }) => rowDomId(row))).toEqual([
        "result-exact",
        "result-file-z.txt",
        "result-file-a.txt",
        "result-pin",
        "result-used",
        "result-rare",
      ]);
    });

    it("keeps an exact program keyword above the built-ins", () => {
      const rows = mergeRows(
        { entries: [{ item: entry("a", "Visual Studio Code", { keywords: ["vsc"] }), score: 3, keywordIndex: 0 }] },
        "vsc",
      );
      expect(rows[0].row.type).toBe("entry");
    });

    it("lists notes for a query and all notes for the notes prefix", () => {
      const notes = [note("n1", "周报"), note("n2", "购物")];
      expect(mergeRows({ entries: [], notes }, "周报").map((r) => r.row.type)).toEqual(["note"]);
      const all = mergeRows({ entries: [], notes, allNotes: true }, "");
      expect(all.filter((r) => r.row.type === "note")).toHaveLength(2);
    });

    it("offers system commands only when asked", () => {
      const common = systemCommandsFor("");
      expect(common.map((c) => c.id)).toContain("lock");
      expect(common.map((c) => c.id)).not.toContain("shutdown");
      expect(systemCommandsFor("关机").map((c) => c.id)).toEqual(["shutdown"]);
      expect(systemCommandsFor("系统")).toHaveLength(SYSTEM_COMMANDS.length);
    });

    it("lists only programs on the launch screen and keeps the typed list whole", () => {
      const entries = [{ item: entry("a", "Notepad"), score: 0, keywordIndex: 0 }];
      const launch = mergeRows({ entries, entriesOnly: true }, "");
      expect(launch.map((r) => r.row.type)).toEqual(["entry"]);
      expect(mergeRows({ entries }, "").map((r) => r.row.type)).toContain("command");
      // Typing still reaches the built-ins and system commands.
      expect(mergeRows({ entries: [], entriesOnly: true }, "锁屏").map((r) => r.row.type)).toEqual([
        "system",
      ]);
      expect(mergeRows({ entries: [], entriesOnly: true }, "剪贴板").map((r) => r.row.type)).toEqual([
        "command",
      ]);
    });

    it("lists Everything hits above programs in their own order", () => {
      const entries = [{ item: entry("a", "Notepad"), score: 0, keywordIndex: 0 }];
      const files = [
        { path: "C:\a\one.txt", name: "one.txt", size: 1, modified: 0 },
        { path: "C:\a\two.txt", name: "two.txt", size: 2, modified: 0 },
      ];
      const rows = mergeRows({ entries, files }, "f txt");
      const types = rows.map((r) => r.row.type);
      expect(types.slice(0, 2)).toEqual(["file", "file"]);
      expect(types).not.toContain("quicklink");
      expect((rows[0].row as { hit: { name: string } }).hit.name).toBe("one.txt");
    });

    it("puts the qr row above programs and leaves it out when empty", () => {
      const entries = [{ item: entry("a", "Notepad"), score: 0, keywordIndex: 0 }];
      const withQr = mergeRows({ entries, qr: "https://example.com" }, "qr https://example.com");
      expect(withQr[0].row).toEqual({ type: "qr", text: "https://example.com" });
      expect(withQr.map((r) => r.row.type)).not.toContain("quicklink");
      expect(mergeRows({ entries, qr: null }, "qr ").map((r) => r.row.type)).not.toContain("qr");
    });
  });
}
