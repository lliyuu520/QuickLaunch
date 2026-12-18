import type { LauncherEntry } from "./types";

/**
 * Quicklinks: entries whose target contains `{query}` (a web search, a URL
 * template, a command-line template). Typing `gh tauri` expands the link's
 * first word and opens it with "tauri".
 */

export interface QuicklinkMatch {
  entry: LauncherEntry;
  /** The text after the link's word ("tauri"). */
  query: string;
  /** The target with `{query}` replaced; also what gets shown. */
  target: string;
}

/** Form-style query encoding: spaces become '+'. */
export function encodeQuery(query: string): string {
  return encodeURIComponent(query.trim()).replace(/%20/g, "+");
}

export function isQuicklink(entry: LauncherEntry): boolean {
  return entry.target.includes("{query}");
}

/** Match whole words; a longer alias reserves its prefix even before an argument is typed. */
export function resolveQuicklink(entries: LauncherEntry[], rawQuery: string): QuicklinkMatch | null {
  const words = Array.from(rawQuery.matchAll(/\S+/g));
  if (words.length < 2) return null;
  const lower = words.map(([word]) => word.toLocaleLowerCase());
  let best: LauncherEntry | undefined;
  let consumed = 0;
  for (const entry of entries) {
    if (!isQuicklink(entry)) continue;
    for (const label of [entry.name, ...entry.keywords]) {
      const parts = label.toLocaleLowerCase().match(/\S+/g);
      if (!parts || parts.length <= consumed || parts.length > words.length) continue;
      if (parts.every((word, i) => word === lower[i])) {
        best = entry;
        consumed = parts.length;
      }
    }
  }
  if (!best || consumed === words.length) return null;
  const query = rawQuery.slice(words[consumed].index).trimEnd();
  return { entry: best, query, target: best.target.replaceAll("{query}", encodeQuery(query)) };
}

/** URL without scheme, for the row subtitle ("github.com/search?q=…"). */
export function shortTarget(target: string): string {
  return target.replace(/^https?:\/\//i, "");
}

if (import.meta.vitest) {
  const { describe, it, expect } = import.meta.vitest;
  const link = (name: string, target: string, keywords: string[] = []): LauncherEntry => ({
    id: name,
    kind: "url",
    name,
    target,
    keywords,
    pinned: false,
    useCount: 0,
  });

  describe("resolveQuicklink", () => {
    const entries = [
      link("GitHub", "https://github.com/search?q={query}", ["gh"]),
      link("百度", "https://www.baidu.com/s?wd={query}", ["bd"]),
      link("Plain", "https://example.com"),
    ];

    it("fills the query into the link named by the first word", () => {
      const match = resolveQuicklink(entries, "gh tauri window");
      expect(match?.entry.name).toBe("GitHub");
      expect(match?.query).toBe("tauri window");
      expect(match?.target).toBe("https://github.com/search?q=tauri+window");
      expect(resolveQuicklink(entries, "bd 中文")?.target).toBe(
        "https://www.baidu.com/s?wd=%E4%B8%AD%E6%96%87",
      );
    });

    it("consumes the longest complete name or keyword, preserving the remaining query", () => {
      const generic = link("gh", "https://example.com/all?q={query}");
      const issues = link("GitHub Issues", "https://example.com/issues?q={query}", ["gh issue"]);
      const links = [generic, issues];
      expect(resolveQuicklink(links, " GH\tissue  123  open ")).toEqual({
        entry: issues, query: "123  open", target: "https://example.com/issues?q=123++open",
      });
      expect(resolveQuicklink(links, "github issues 42")?.entry).toBe(issues);
      expect(resolveQuicklink(links, "gh issued 123")?.entry).toBe(generic);
      expect(resolveQuicklink(links, "g 123")).toBeNull();
      expect(resolveQuicklink(links, "gh issue")).toBeNull();
    });

    it("needs a name and a query", () => {
      expect(resolveQuicklink(entries, "gh")).toBeNull();
      expect(resolveQuicklink(entries, "plain hi")).toBeNull();
      expect(resolveQuicklink(entries, "zzz hi")).toBeNull();
    });
  });
}
