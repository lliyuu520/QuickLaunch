import type { LauncherEntry } from "./types";
import { matchesPinyin } from "./pinyin";

/** Generic score carrier so programs and built-in commands share one order. */
export interface Ranked<T = LauncherEntry> {
  item: T;
  score: number;
  /** Index of the first matched keyword, used only as a last tiebreaker. */
  keywordIndex: number;
}

/** Matching tiers, higher is better. */
const TIER = {
  nameExact: 4,
  namePrefix: 3,
  keywordExact: 3,
  keywordPrefix: 2,
  /** Every query word found in the name (any order): "code studio". */
  nameAllWords: 1.9,
  pathExact: 1.8,
  pathContains: 1.5,
  /** Chinese pinyin full or initials, "weixin"/"wx" for 微信. */
  pinyinPrefix: 1.4,
  /** First-letter subsequence anywhere: "ps" for "PowerShell". */
  fuzzy: 1.2,
  nameContains: 1,
  keywordContains: 1,
} as const;

/** Last path component of a target, lowercased, without a query string. */
function targetStem(entry: LauncherEntry): string {
  const target = entry.target.split("?")[0].replace(/[\\/]+$/, "");
  return (target.split(/[\\/]/).pop() ?? "").toLocaleLowerCase();
}

/** The host of a URL target, lowercased: "https://github.com/x" → "github.com". */
function targetHost(entry: LauncherEntry): string {
  if (entry.kind !== "url") return "";
  const rest = entry.target.replace(/^[a-z]+:\/\//i, "");
  return (rest.split(/[/?#]/)[0] ?? "").toLocaleLowerCase();
}

interface SearchFields {
  rawName: string;
  kind: LauncherEntry["kind"];
  target: string;
  rawKeywords: string[];
  name: string;
  stem: string;
  withoutExt: string;
  host: string;
  keywords: string[];
}

const fieldsByEntry = new WeakMap<LauncherEntry, SearchFields>();

function prepareEntry(entry: LauncherEntry): SearchFields {
  const cached = fieldsByEntry.get(entry);
  // Entries and their keyword arrays can both be edited in place.
  if (
    cached &&
    cached.rawName === entry.name &&
    cached.kind === entry.kind &&
    cached.target === entry.target &&
    cached.rawKeywords.length === entry.keywords.length &&
    cached.rawKeywords.every((keyword, i) => keyword === entry.keywords[i])
  ) {
    return cached;
  }

  const stem = targetStem(entry);
  const fields = {
    rawName: entry.name,
    kind: entry.kind,
    target: entry.target,
    rawKeywords: entry.keywords.slice(),
    name: entry.name.toLocaleLowerCase(),
    stem,
    withoutExt: stem.replace(/\.[a-z0-9]+$/, ""),
    host: targetHost(entry),
    keywords: entry.keywords.map((keyword) => keyword.toLocaleLowerCase()),
  };
  fieldsByEntry.set(entry, fields);
  return fields;
}

function matchTier(fields: SearchFields, query: string, words: string[]): { tier: number; keywordIndex: number } | null {
  const { name, stem, withoutExt, host, keywords } = fields;
  let best: { tier: number; keywordIndex: number } | null = null;

  const consider = (tier: number, keywordIndex = 0) => {
    if (!best || tier > best.tier) best = { tier, keywordIndex };
  };

  if (name === query) consider(TIER.nameExact);
  else if (name.startsWith(query)) consider(TIER.namePrefix);
  else if (name.includes(query)) consider(TIER.nameContains);

  // Multi-word AND: every word somewhere in the name, any order.
  if (words.length > 1 && words.every((word) => name.includes(word))) {
    consider(TIER.nameAllWords);
  }

  // The executable / file name and the URL host are what users remember.
  if (stem) {
    // Typing the extension is allowed ("code.exe"); it is otherwise ignored
    // so "code" finds Code.exe.
    if (withoutExt === query || stem === query) consider(TIER.pathExact);
    else if (withoutExt.includes(query) || stem.includes(query)) consider(TIER.pathContains);
  }
  if (host) {
    if (host === query || host.startsWith(`www.${query}`)) consider(TIER.pathExact);
    else if (host.includes(query)) consider(TIER.pathContains);
  }

  // The same text may also be a keyword ("vsc" as a prefix of "vscode").
  keywords.forEach((keyword, index) => {
    if (!keyword) return;
    if (keyword === query) consider(TIER.keywordExact, index);
    else if (keyword.startsWith(query)) consider(TIER.keywordPrefix, index);
    else if (keyword.includes(query)) consider(TIER.keywordContains, index);
  });

  return best;
}

function isSubsequence(needle: string, haystack: string): boolean {
  let at = 0;
  for (const char of haystack) {
    if (char === needle[at]) at += 1;
    if (at === needle.length) return true;
  }
  return false;
}

function usageKey(entry: LauncherEntry) {
  return [entry.pinned ? 1 : 0, entry.useCount, entry.lastUsedAt ?? 0] as const;
}

/** Total order used for the empty query: pinned, then usage, then name/id. */
export function compareUsage(a: LauncherEntry, b: LauncherEntry): number {
  const [pa, ua, la] = usageKey(a);
  const [pb, ub, lb] = usageKey(b);
  if (pa !== pb) return pb - pa;
  if (ua !== ub) return ub - ua;
  if (la !== lb) return lb - la;
  const byName = a.name.localeCompare(b.name, "zh-Hans-CN");
  if (byName !== 0) return byName;
  return a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
}

/** Score matches in input order for callers that sort multiple sources together. */
export function matchEntries(entries: LauncherEntry[], rawQuery: string): Ranked[] {
  const query = rawQuery.trim().toLocaleLowerCase();
  if (!query) {
    return entries.map((item) => ({ item, score: 0, keywordIndex: 0 }));
  }

  const words = query.split(/\s+/);
  // Subsequence matching already skips separators for alphanumeric queries.
  const allowFuzzy = /^[a-z0-9]{3,12}$/.test(query);
  const ranked: Ranked[] = [];
  for (const entry of entries) {
    const fields = prepareEntry(entry);
    const match = matchTier(fields, query, words);
    if (match) ranked.push({ item: entry, score: match.tier, keywordIndex: match.keywordIndex });
    else if (matchesPinyin(entry, query)) {
      ranked.push({ item: entry, score: TIER.pinyinPrefix, keywordIndex: 0 });
    } else if (allowFuzzy && isSubsequence(query, fields.name)) {
      ranked.push({ item: entry, score: TIER.fuzzy, keywordIndex: 0 });
    }
  }

  return ranked;
}

/**
 * Filters and ranks entries. Non-empty queries are case-insensitive; equal
 * match quality falls back to pinned, use count and recency, and every
 * remaining tie is broken deterministically so the order never flickers.
 */
export function search(entries: LauncherEntry[], rawQuery: string): Ranked[] {
  return matchEntries(entries, rawQuery).sort((a, b) => {
    if (a.score !== b.score) return b.score - a.score;
    const usage = compareUsage(a.item, b.item);
    if (usage !== 0) return usage;
    return a.keywordIndex - b.keywordIndex;
  });
}

if (import.meta.vitest) {
  const { describe, it, expect } = import.meta.vitest;
  const base = (over: Partial<LauncherEntry>): LauncherEntry => ({
    id: "x",
    kind: "file",
    name: "x",
    target: "C:\\x",
    keywords: [],
    pinned: false,
    useCount: 0,
    ...over,
  });

  it("matchEntries scores hits in input order and leaves sorting to the caller", () => {
    const alias = base({ id: "alias", keywords: ["other", "CODE"] });
    const exact = base({ id: "exact", name: "Code", pinned: true });
    const entries = [alias, base({ id: "miss" }), exact];

    expect(matchEntries(entries, " Code ")).toEqual([
      { item: alias, score: 3, keywordIndex: 1 },
      { item: exact, score: 4, keywordIndex: 0 },
    ]);
    expect(search(entries, " Code ").map((r) => r.item.id)).toEqual(["exact", "alias"]);
    expect(matchEntries(entries, "  ").map((r) => r.item.id)).toEqual(["alias", "miss", "exact"]);
  });

  describe("search", () => {
    it("matches only the current name and pinyin after an in-place rename", () => {
      const entry = base({ name: "微信" });
      expect(search([entry], "wx")).toEqual([{ item: entry, score: 1.4, keywordIndex: 0 }]);

      entry.name = "计算器";
      expect(matchEntries([entry], "wx")).toEqual([]);
      expect(search([entry], "微信")).toEqual([]);
      expect(search([entry], "计算器")[0].score).toBe(4);
      expect(search([entry], "jsq")[0].score).toBe(1.4);
      expect(matchEntries([entry], "jisuanqi")[0].score).toBe(1.4);
    });

    it("tracks target, kind and keyword edits without replacing the entry", () => {
      const entry = base({ target: "C:\\Apps\\Old.exe", keywords: ["one", "two"] });
      expect(search([entry], "old")[0].score).toBe(1.8);

      entry.target = "https://Example.org/New.exe?from=old";
      expect(search([entry], "old")).toEqual([]);
      expect(search([entry], "new")[0].score).toBe(1.8);
      expect(search([entry], "example.org")).toEqual([]);
      entry.kind = "url";
      expect(matchEntries([entry], "example.org")[0].score).toBe(1.8);

      entry.keywords[1] = "NEW";
      expect(search([entry], "two")).toEqual([]);
      expect(matchEntries([entry], "new")).toEqual([{ item: entry, score: 3, keywordIndex: 1 }]);
      entry.keywords.pop();
      expect(search([entry], "new")[0].score).toBe(1.8);
    });

    it("matches names case-insensitively by prefix before contains", () => {
      const entries = [
        base({ id: "contains", name: "My Notes" }),
        base({ id: "prefix", name: "Notepad" }),
      ];
      const ranked = search(entries, "note");
      expect(ranked.map((r) => r.item.id)).toEqual(["prefix", "contains"]);
    });

    it("uses keywords and keeps exact keyword matches on top", () => {
      const entries = [
        base({ id: "a", name: "Visual Studio Code", keywords: ["vsc"] }),
        base({ id: "b", name: "Vscode Helper", keywords: [] }),
      ];
      expect(search(entries, "vsc")[0].item.id).toBe("a");
    });

    it("falls back to pinned, use count and recency", () => {
      const entries = [
        base({ id: "old", name: "tool a", useCount: 9, lastUsedAt: 1 }),
        base({ id: "pinned", name: "tool b", pinned: true }),
        base({ id: "recent", name: "tool c", useCount: 9, lastUsedAt: 5 }),
      ];
      expect(search(entries, "tool").map((r) => r.item.id)).toEqual(["pinned", "recent", "old"]);
    });

    it("is deterministic for identical entries", () => {
      const entries = [base({ id: "b", name: "same" }), base({ id: "a", name: "same" })];
      expect(search(entries, "same").map((r) => r.item.id)).toEqual(["a", "b"]);
      expect(search(entries, "").map((r) => r.item.id)).toEqual(["a", "b"]);
    });

    it("returns every entry for an empty query, pinned first", () => {
      const entries = [base({ id: "a" }), base({ id: "p", pinned: true })];
      expect(search(entries, "  ").map((r) => r.item.id)).toEqual(["p", "a"]);
    });

    it("returns nothing when no name or keyword matches", () => {
      expect(search([base({ name: "notepad" })], "zzz")).toEqual([]);
    });

    it("matches multi-word names in any order and the target file name", () => {
      const entries = [
        base({ id: "vsc", name: "Visual Studio Code", target: "C:\\Apps\\Code.exe" }),
        base({ id: "wx", name: "微信", target: "D:\\Tencent\\WeChat\\WeChat.exe" }),
      ];
      expect(search(entries, "code studio").map((r) => r.item.id)).toEqual(["vsc"]);
      expect(search(entries, "code.exe").map((r) => r.item.id)).toEqual(["vsc"]);
      expect(search(entries, "wechat").map((r) => r.item.id)).toEqual(["wx"]);
    });

    it("matches URL hosts and pinyin initials", () => {
      const entries = [
        base({ id: "gh", name: "GitHub", kind: "url", target: "https://github.com/tauri" }),
        base({ id: "jsq", name: "计算器" }),
      ];
      expect(search(entries, "github.com").map((r) => r.item.id)).toEqual(["gh"]);
      expect(search(entries, "jsq").map((r) => r.item.id)).toEqual(["jsq"]);
      expect(search(entries, "jisuanqi").map((r) => r.item.id)).toEqual(["jsq"]);
    });

    it("falls back to a fuzzy letter sequence only when nothing else matches", () => {
      const entries = [base({ id: "ps", name: "PowerShell" }), base({ id: "x", name: "Powers" })];
      expect(search(entries, "pshell").map((r) => r.item.id)).toEqual(["ps"]);
      expect(search([base({ name: "notepad" })], "np")).toEqual([]);
    });
  });
}
