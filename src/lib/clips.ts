import type { ClipboardSnapshot, ClipItem } from "./types";

export const EMPTY_CLIP_SNAPSHOT: ClipboardSnapshot = { revision: -1, items: [] };

export function latestClipSnapshot(current: ClipboardSnapshot, next: ClipboardSnapshot): ClipboardSnapshot {
  return next.revision > current.revision ? next : current;
}

export type ClipFilter = "all" | "text" | "image" | "pinned";

export const CLIP_FILTER_LABEL: Record<ClipFilter, string> = {
  all: "全部",
  text: "文本",
  image: "图片",
  pinned: "已固定",
};

/** Longest preview kept for a text item; the detail line shows at most a few. */
export const PREVIEW_CHARS = 400;

/** File name of a path ("C:\a\b.txt" → "b.txt"). */
export function baseName(path: string): string {
  const parts = path.split(new RegExp("[\\\\/]")).filter(Boolean);
  return parts[parts.length - 1] ?? path;
}

/** The clipboard text holds a single colour: `#rgb`, `#rrggbb`, `#rrggbbaa`
 * or `rgb(…)`, so the row can show the swatch. */
export function clipColor(item: ClipItem): string | null {
  const text = (item.text ?? "").trim();
  if (/^#[0-9a-f]{3}$|^#[0-9a-f]{6}$/i.test(text)) return text;
  if (/^rgb\(\s*\d{1,3}\s*,\s*\d{1,3}\s*,\s*\d{1,3}\s*\)$/i.test(text)) return text;
  return null;
}

/** "a.txt 等 3 个文件" for a file copy row. */
export function filesPreview(files: string[]): string {
  const names = files.map(baseName);
  if (names.length === 1) return names[0];
  return `${names[0]} 等 ${names.length} 个`;
}

/** One-line preview: blank lines collapse, tabs become spaces. */
export function clipPreview(item: ClipItem): string {
  if (item.files?.length) {
    return filesPreview(item.files);
  }
  if (item.kind === "image") {
    const size = `${item.width}×${item.height}`;
    return item.imageSource === "screen" ? `屏幕区域 ${size}` : `图片 ${size}`;
  }
  const text = (item.text ?? "").slice(0, PREVIEW_CHARS);
  return text.replace(/\t/g, "    ").replace(/\r\n/g, "\n").trim();
}

/** Extra detail for the meta line: line or character count of a text copy. */
export function clipSubtitle(item: ClipItem): string {
  if (item.files?.length) {
    const dirs = item.files.filter((path) => !new RegExp("\\\\.[^\\\\/]+$").test(path)).length;
    return dirs === item.files.length ? `${item.files.length} 个文件夹` : `${item.files.length} 个文件`;
  }
  if (item.kind === "image") {
    return "";
  }
  const lines = (item.text ?? "").split(/\r\n|\r|\n/).filter((line) => line.trim() !== "");
  if (lines.length > 1) {
    return `${lines.length} 行`;
  }
  const chars = Array.from((item.text ?? "").trim()).length;
  return chars > 60 ? `${chars} 个字符` : "";
}

/**
 * Filters the history. Pinned items always stay on top of their group — the
 * same order the backend stores — and the query matches text items (and, for
 * images, the app they came from).
 */
export function filterClips(items: ClipItem[], filter: ClipFilter, query: string): ClipItem[] {
  const needle = query.trim().toLocaleLowerCase();
  return items.filter((item) => {
    if (filter === "text" && item.kind !== "text") return false;
    if (filter === "image" && item.kind !== "image") return false;
    if (filter === "pinned" && !item.pinned) return false;
    if (!needle) return true;
    if (item.kind !== "text") {
      return sourceLabel(item.source).toLocaleLowerCase().includes(needle.replace(/\.exe$/, ""));
    }
    return (item.text ?? "").toLocaleLowerCase().includes(needle);
  });
}

/** "合并成一行": soft-wrapped lines are joined, blank lines stay as breaks. */
export function cleanText(text: string): string {
  const lines = text.replace(/\r\n?/g, "\n").split("\n");
  let out = "";
  for (const raw of lines) {
    const line = raw.trim();
    if (!line) {
      if (out && !out.endsWith("\n\n")) out += "\n\n";
      continue;
    }
    if (!out || out.endsWith("\n\n")) {
      out += line;
    } else {
      out += ` ${line}`;
    }
  }
  return out.trim();
}

/** Executable name without the extension, for the "来源" chip. */
export function sourceLabel(source: string): string {
  return source.replace(/\.exe$/i, "") || "未知来源";
}

/** Compact relative time: it changes as the list is re-read, not on a timer. */
export function relativeTime(createdAt: number, now = Date.now()): string {
  const seconds = Math.max(0, Math.round((now - createdAt) / 1000));
  if (seconds < 45) return "刚刚";
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} 分钟前`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return `${hours} 小时前`;
  const days = Math.round(hours / 24);
  if (days < 7) return `${days} 天前`;
  return new Date(createdAt).toLocaleDateString("zh-CN");
}

if (import.meta.vitest) {
  const { describe, it, expect } = import.meta.vitest;
  const text = (id: string, body: string, over: Partial<ClipItem> = {}): ClipItem => ({
    id,
    kind: "text",
    text: body,
    width: 0,
    height: 0,
    pinned: false,
    createdAt: 0,
    source: "code.exe",
    ...over,
  });
  const image = (id: string, over: Partial<ClipItem> = {}): ClipItem => ({
    id,
    kind: "image",
    width: 800,
    height: 600,
    pinned: false,
    createdAt: 0,
    source: "snippingtool.exe",
    imageSource: "clipboard",
    ...over,
  });

  it("keeps a deletion or clear when an older capture or command reply arrives late", () => {
    const first = { revision: 0, items: [image("photo")] };
    const added = { revision: 1, items: [text("note", "saved"), ...first.items] };
    const deleted = { revision: 2, items: [added.items[0]] };
    const cleared = { revision: 3, items: [] };
    expect([first, added, deleted, added, first].reduce(latestClipSnapshot, EMPTY_CLIP_SNAPSHOT)).toBe(deleted);
    expect([cleared, deleted, added].reduce(latestClipSnapshot, first)).toBe(cleared);
    expect(latestClipSnapshot(EMPTY_CLIP_SNAPSHOT, first)).toBe(first);
    expect(latestClipSnapshot(first, { ...first })).toBe(first);
  });

  describe("filterClips", () => {
    const items = [
      text("a", "Hello World"),
      text("b", "second item", { pinned: true }),
      image("c"),
    ];

    it("keeps order and returns everything for no filter", () => {
      expect(filterClips(items, "all", "  ").map((i) => i.id)).toEqual(["a", "b", "c"]);
    });

    it("filters by kind and pinned state", () => {
      expect(filterClips(items, "text", "").map((i) => i.id)).toEqual(["a", "b"]);
      expect(filterClips(items, "image", "").map((i) => i.id)).toEqual(["c"]);
      expect(filterClips(items, "pinned", "").map((i) => i.id)).toEqual(["b"]);
    });

    it("searches text case-insensitively and images by their source app", () => {
      expect(filterClips(items, "all", "world").map((i) => i.id)).toEqual(["a"]);
      expect(filterClips(items, "all", "zzz")).toEqual([]);
      expect(filterClips(items, "all", "snippingtool").map((i) => i.id)).toEqual(["c"]);
    });
  });

  describe("file copies", () => {
    const files = text("f", "C:\\a\\one.txt\r\nC:\\a\\two", {
      files: ["C:\\a\\one.txt", "C:\\a\\two"],
    });
    it("previews names and counts", () => {
      expect(clipPreview(files)).toBe("one.txt 等 2 个");
      expect(clipSubtitle(files)).toBe("2 个文件");
      expect(filesPreview(["C:\\only.txt"])).toBe("only.txt");
      expect(baseName("D:\\x\\y\\")).toBe("y");
    });
  });

  describe("clipColor", () => {
    it("recognises a bare colour value", () => {
      expect(clipColor(text("c", "#1f6feb"))).toBe("#1f6feb");
      expect(clipColor(text("c", "rgb(255, 0, 0)"))).toBe("rgb(255, 0, 0)");
      expect(clipColor(text("c", "#abc tells a story"))).toBeNull();
      expect(clipColor(text("c", "ff0000"))).toBeNull();
    });
  });

  describe("cleanText", () => {
    it("joins soft-wrapped lines and keeps paragraph breaks", () => {
      const input = ["a", "b", "c", "", "d", "", "tail"].join("\n");
      expect(cleanText(input)).toBe("a b c\n\nd\n\ntail");
      expect(cleanText("  \n x \n")).toBe("x");
      expect(cleanText("")).toBe("");
    });
  });

  describe("clipPreview", () => {
    it("collapses tabs and keeps multiline text", () => {
      expect(clipPreview(text("a", "a\tb\r\nc"))).toBe("a    b\nc");
    });

    it("labels images by size", () => {
      expect(clipPreview(image("c"))).toBe("图片 800×600");
    });
  });

  describe("relativeTime", () => {
    it("switches units", () => {
      const now = 10_000_000;
      expect(relativeTime(now - 5_000, now)).toBe("刚刚");
      expect(relativeTime(now - 5 * 60_000, now)).toBe("5 分钟前");
      expect(relativeTime(now - 3 * 3_600_000, now)).toBe("3 小时前");
    });
  });
}
