import type { NoteColor, NoteItem } from "./types";

export function isListDelete(
  query: string,
  event: Pick<KeyboardEvent, "key"> & Partial<Pick<KeyboardEvent, "ctrlKey" | "metaKey" | "altKey" | "shiftKey" | "repeat">>,
): boolean {
  return query === "" && event.key === "Delete" && !event.repeat &&
    !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;
}

export const NOTE_COLORS: NoteColor[] = ["default", "yellow", "blue", "green", "pink"];

export const NOTE_COLOR_LABEL: Record<NoteColor, string> = {
  default: "默认",
  yellow: "黄",
  blue: "蓝",
  green: "绿",
  pink: "粉",
};

/** Title shown for a note: the explicit title, else the first content line. */
export function noteTitle(note: NoteItem): string {
  const title = note.title.trim();
  if (title) return title;
  const line = note.content
    .split(/\r?\n/)
    .map((text) => text.replace(/^[-*#>\s]+/, "").trim())
    .find((text) => text !== "" && !text.startsWith("[ ]") && !text.startsWith("[x]"));
  return line ? Array.from(line).slice(0, 80).join("") : "（空白便签）";
}

/** One-line preview of the body (title line omitted when it is the first line). */
export function notePreview(note: NoteItem, limit = 120): string {
  const lines = note.content
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line !== "");
  if (note.title.trim() && lines[0] === note.title.trim()) lines.shift();
  return Array.from(lines.join(" ")).slice(0, limit).join("");
}

/** A checkbox line: `- [ ] text`, `* [x] text`, `1. [ ] text` (indent kept). */
export interface NoteLine {
  text: string;
  /** 0-based index within the note, used by toggle_note_checkbox. */
  index: number;
  checkbox?: boolean;
  checked?: boolean;
}

const CHECKBOX = /^(\s*(?:[-*+]|\d+\.)\s+)\[([ xX])\]\s?(.*)$/;

/** Splits a note body into display lines, flagging todo items. */
export function noteLines(content: string): NoteLine[] {
  return content.split(/\r?\n/).map((text, index) => {
    const match = CHECKBOX.exec(text);
    if (!match) return { text, index };
    return {
      text: `${match[1].replace(/\s+$/, "")}  ${match[3]}`,
      index,
      checkbox: true,
      checked: match[2] !== " ",
    };
  });
}

/** Number of open todos, for the list badge. */
export function openTodos(note: NoteItem): number {
  let open = 0;
  for (const line of note.content.split(/\r?\n/)) {
    const match = CHECKBOX.exec(line);
    if (match && match[2] === " ") open += 1;
  }
  return open;
}

const SNIPPETS = [
  { token: "{date}", hint: "今天日期" },
  { token: "{time}", hint: "当前时间" },
  { token: "{clipboard}", hint: "当前剪贴板文本" },
];

/** Whether `content` has any `{date}` / `{time}` / `{clipboard}` placeholder. */
export function hasSnippets(content: string): boolean {
  return SNIPPETS.some((snippet) => content.includes(snippet.token));
}

/**
 * Search over title, content and tags. A query with spaces matches when every
 * word is found somewhere (AND), order-insensitive.
 */
export function filterNotes(notes: NoteItem[], rawQuery: string): NoteItem[] {
  const query = rawQuery.trim().toLocaleLowerCase();
  if (!query) return notes;
  const words = query.split(/\s+/).filter(Boolean);
  return notes.filter((note) => {
    const haystack = `${note.title}\n${note.content}\n${note.tags.join(" ")}`.toLocaleLowerCase();
    return words.every((word) => haystack.includes(word));
  });
}

/** "5 分钟前" for the note's last edit; the labels match clips.ts. */
export function noteAge(note: NoteItem, now = Date.now()): string {
  const minutes = Math.round(Math.max(0, now - note.updatedAt) / 60_000);
  if (minutes < 1) return "刚刚";
  if (minutes < 60) return `${minutes} 分钟前`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return `${hours} 小时前`;
  const days = Math.round(hours / 24);
  if (days < 7) return `${days} 天前`;
  return new Date(note.updatedAt).toLocaleDateString("zh-CN");
}

if (import.meta.vitest) {
  const { describe, it, expect } = import.meta.vitest;
  const note = (over: Partial<NoteItem>): NoteItem => ({
    id: "n",
    title: "",
    content: "first line",
    tags: [],
    color: "default",
    pinned: false,
    createdAt: 0,
    updatedAt: 0,
    ...over,
  });

  it("reserves modified and editing keys for text, never deletes on repeat", () => {
    expect(isListDelete("", { key: "Delete" })).toBe(true);
    expect(isListDelete("n 草稿", { key: "Backspace", ctrlKey: true })).toBe(false);
    expect(isListDelete("筛选", { key: "Delete" })).toBe(false);
    expect(isListDelete("", { key: "Delete", ctrlKey: true })).toBe(false);
    expect(isListDelete("", { key: "Delete", repeat: true })).toBe(false);
  });

  describe("noteTitle", () => {
    it("prefers the title, else the first meaningful line", () => {
      expect(noteTitle(note({ title: "  手动 " }))).toBe("手动");
      expect(noteTitle(note({ content: "- [ ] task\n# 会议要点" }))).toBe("会议要点");
      expect(noteTitle(note({ content: "  " }))).toBe("（空白便签）");
    });
  });

  describe("noteLines", () => {
    it("flags checkboxes and keeps indices", () => {
      const lines = noteLines("intro\n  - [ ] a\n1. [X] b");
      expect(lines.map((l) => l.index)).toEqual([0, 1, 2]);
      expect(lines[1]).toMatchObject({ checkbox: true, checked: false });
      expect(lines[2]).toMatchObject({ checkbox: true, checked: true });
      expect(lines[0].checkbox).toBeUndefined();
      expect(notePreview(note({ content: "intro\n  - [ ] a" }))).toBe("intro - [ ] a");
      expect(openTodos(note({ content: "- [ ] a\n- [x] b\n- [ ] c" }))).toBe(2);
    });
  });

  describe("filterNotes", () => {
    const notes = [
      note({ id: "a", title: "周报", content: "- [ ] 写周报", tags: ["工作"] }),
      note({ id: "b", content: "shopping list" }),
    ];
    it("matches all words across title, body and tags", () => {
      expect(filterNotes(notes, "周报").map((n) => n.id)).toEqual(["a"]);
      expect(filterNotes(notes, "工作 写").map((n) => n.id)).toEqual(["a"]);
      expect(filterNotes(notes, "shopping 工作")).toEqual([]);
      expect(filterNotes(notes, "  ").map((n) => n.id)).toEqual(["a", "b"]);
    });
    it("reports snippet placeholders and age units", () => {
      expect(hasSnippets("done {date}")).toBe(true);
      expect(hasSnippets("plain")).toBe(false);
      const now = 10_000_000;
      expect(noteAge(note({ updatedAt: now - 5_000 }), now)).toBe("刚刚");
      expect(noteAge(note({ updatedAt: now - 2 * 86_400_000 }), now)).toBe("2 天前");
    });
  });
}
