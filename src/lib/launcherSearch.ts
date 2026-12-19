/** Prefixes typed in the search box: "n " captures a note, "c " searches the
 * clipboard history, "s " the skills sheet. */
export const NOTE_PREFIX = /^n\s(.*)$/s;
export const SKILL_PREFIX = /^s\s(.*)$/s;
export const CLIP_PREFIX = /^c\s(.*)$/s;
/** "qr <text>": a QR code for the rest of the line (not a view switch). */
export const QR_PREFIX = /^qr\s+(.*)$/is;
/** "f <word>": full-disk file search through Everything (when installed). */
export const FILE_PREFIX = /^f\s+(.*)$/is;
export const FILE_SEARCH_NOTICE = {
  waiting: "正在搜索文件…",
  empty: "没有找到匹配的文件",
  missing: "未找到 Everything 命令行工具 es.exe",
  failed: "文件搜索失败，请确认 Everything 正在运行后重试",
} as const;

/** Splits "s <text>" / "n <text>" / "c <text>" off the query. The skill prefix
 * is checked before the clipboard one because both start with "s". */
export function matchPrefix(query: string): { kind: "note" | "skill" | "clip"; text: string } | null {
  for (const [kind, pattern] of [
    ["note", NOTE_PREFIX],
    ["skill", SKILL_PREFIX],
    ["clip", CLIP_PREFIX],
  ] as const) {
    const match = pattern.exec(query);
    if (match) return { kind, text: match[1] };
  }
  return null;
}

/** What the QR tile encodes: the text after an existing `qr ` prefix, or
 * the whole search box when it holds plain text. Null when there is nothing
 * to encode yet (empty box, or another prefix like `c ` owns the text), so
 * the tile lets the user type the content instead. */
export function qrTileContent(query: string): string | null {
  const trimmed = query.trim();
  if (!trimmed) return null;
  const prefixed = QR_PREFIX.exec(query)?.[1].trim();
  if (prefixed) return prefixed;
  // A lone prefix word ("qr", "c") is a prefix waiting for its text - under
  // a Chinese IME the space after it is swallowed - not content to encode.
  if (/^(qr|[cnsf])$/i.test(trimmed) || matchPrefix(trimmed) || FILE_PREFIX.test(trimmed)) return null;
  return trimmed;
}

/** A pasted web address, opened directly instead of searched for. */
export function isWebUrl(text: string): boolean {
  return new RegExp("^https?://[^\\s]+\\.\\S+$", "i").test(text.trim());
}

/** An existing local file or folder path. The frontend cannot stat files, so
 * the backend checks; this only recognises the shape. */
export function isLocalPath(text: string): boolean {
  const value = text.trim().replace(/^"|"$/g, "");
  if (/\s/.test(value)) return false;
  return new RegExp("^[A-Za-z]:[\\\\/]").test(value) || value.startsWith("\\\\");
}

if (import.meta.vitest) {
  const { it, expect } = import.meta.vitest;

  it("splits only the known space-prefixes from the query", () => {
    expect(matchPrefix("n 写周报")).toEqual({ kind: "note", text: "写周报" });
    expect(matchPrefix("s 二维码")).toEqual({ kind: "skill", text: "二维码" });
    expect(matchPrefix("c 密码")).toEqual({ kind: "clip", text: "密码" });
    expect(matchPrefix("name")).toBeNull();
    expect(matchPrefix("n")).toBeNull();
    expect(matchPrefix("c\ttext")).toEqual({ kind: "clip", text: "text" });
  });

  it("qr tile encodes plain text and defers to other prefixes", () => {
    expect(qrTileContent("hello world")).toBe("hello world");
    expect(qrTileContent("qr https://example.com")).toBe("https://example.com");
    expect(qrTileContent("qr")).toBeNull();
    expect(qrTileContent("qr ")).toBeNull();
    expect(qrTileContent("c")).toBeNull();
    expect(qrTileContent("   ")).toBeNull();
    expect(qrTileContent("c 密码")).toBeNull();
    expect(qrTileContent("f report.pdf")).toBeNull();
  });

  it("recognises pasted URLs and Windows paths by shape only", () => {
    expect(isWebUrl("https://example.com/a?b=1")).toBe(true);
    expect(isWebUrl("  HTTP://Example.com/x ")).toBe(true);
    expect(isWebUrl("ftp://example.com")).toBe(false);
    expect(isWebUrl("https://localhost:3000")).toBe(false);
    expect(isLocalPath("C:\\Tools")).toBe(true);
    expect(isLocalPath('D:/notes/a.md')).toBe(true);
    expect(isLocalPath("\\\\server\\share")).toBe(true);
    expect(isLocalPath("C:\\has space")).toBe(false);
    expect(isLocalPath("plain text")).toBe(false);
  });
}
