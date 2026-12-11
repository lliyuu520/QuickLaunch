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

function matchTier(entry: LauncherEntry, query: string): { tier: number; keywordIndex: number } | null {
  const name = entry.name.toLocaleLowerCase();
  let best: { tier: number; keywordIndex: number } | null = null;

  const consider = (tier: number, keywordIndex = 0) => {
    if (!best || tier > best.tier) best = { tier, keywordIndex };
  };

  if (name === query) consider(TIER.nameExact);
  else if (name.startsWith(query)) consider(TIER.namePrefix);
  else if (name.includes(query)) consider(TIER.nameContains);

  // Multi-word AND: every word somewhere in the name, any order.
  const words = query.split(/\s+/).filter(Boolean);
  if (words.length > 1 && words.every((word) => name.includes(word))) {
    consider(TIER.nameAllWords);
  }

  // The executable / file name and the URL host are what users remember.
  const stem = targetStem(entry);
  if (stem) {
    // Typing the extension is allowed ("code.exe"); it is otherwise ignored
    // so "code" finds Code.exe.
    const withoutExt = stem.replace(/\.[a-z0-9]+$/, "");
    if (withoutExt === query || stem === query) consider(TIER.pathExact);
    else if (withoutExt.includes(query) || stem.includes(query)) consider(TIER.pathContains);
  }
  const host = targetHost(entry);
  if (host) {
    if (host === query || host.startsWith(`www.${query}`)) consider(TIER.pathExact);
    else if (host.includes(query)) consider(TIER.pathContains);
  }

  // The same text may also be a keyword ("vsc" as a prefix of "vscode").
  entry.keywords.forEach((raw, index) => {
    const keyword = raw.toLocaleLowerCase();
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

/** "pshell" finds "PowerShell": typed letters in order, not necessarily
 * adjacent. Short and Latin-only, so it never fires on Chinese names. */
function fuzzyMatch(word: string, name: string): boolean {
  if (word.length < 3 || word.length > 12) return false;
  const compact = name.replace(/[\s\-_.]/g, "");
  return isSubsequence(word, compact);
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

/**
 * Filters and ranks entries. Non-empty queries are case-insensitive; equal
 * match quality falls back to pinned, use count and recency, and every
 * remaining tie is broken deterministically so the order never flickers.
 */
export function search(entries: LauncherEntry[], rawQuery: string): Ranked[] {
  const query = rawQuery.trim().toLocaleLowerCase();
  if (!query) {
    return [...entries].sort(compareUsage).map((entry) => ({
      item: entry,
      score: 0,
      keywordIndex: 0,
    }));
  }

  const ranked: Ranked[] = [];
  for (const entry of entries) {
    const match = matchTier(entry, query);
    if (match) ranked.push({ item: entry, score: match.tier, keywordIndex: match.keywordIndex });
    else if (matchesPinyin(entry, query)) {
      ranked.push({ item: entry, score: TIER.pinyinPrefix, keywordIndex: 0 });
    } else if (/^[a-z0-9]+$/.test(query) && fuzzyMatch(query, entry.name.toLocaleLowerCase())) {
      ranked.push({ item: entry, score: TIER.fuzzy, keywordIndex: 0 });
    }
  }

  ranked.sort((a, b) => {
    if (a.score !== b.score) return b.score - a.score;
    const usage = compareUsage(a.item, b.item);
    if (usage !== 0) return usage;
    return a.keywordIndex - b.keywordIndex;
  });
  return ranked;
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

  describe("search", () => {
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
