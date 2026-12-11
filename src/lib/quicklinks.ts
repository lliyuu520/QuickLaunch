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

/** URL-encodes a query; spaces become %20, which every search engine takes. */
export function encodeQuery(query: string): string {
  return encodeURIComponent(query.trim()).replace(/%20/g, "+");
}

export function isQuicklink(entry: LauncherEntry): boolean {
  return entry.target.includes("{query}");
}

/** The first word must be the link's name or one of its keywords. */
function headMatches(entry: LauncherEntry, head: string): boolean {
  const lower = head.toLocaleLowerCase();
  const name = entry.name.toLocaleLowerCase();
  if (name === lower || name.startsWith(lower) || name.includes(lower)) return true;
  return entry.keywords.some((keyword) => {
    const word = keyword.toLocaleLowerCase();
    return word === lower || word.startsWith(lower) || lower.startsWith(word);
  });
}

/**
 * Finds the link a query is asking to fill in. Needs at least two words: the
 * first names the link, the rest is the query. The longest name wins, so "gh"
 * and "gh issue" can both exist.
 */
export function resolveQuicklink(entries: LauncherEntry[], rawQuery: string): QuicklinkMatch | null {
  const query = rawQuery.trim();
  const space = query.search(/\s/);
  if (space <= 0) return null;
  const head = query.slice(0, space);
  const rest = query.slice(space).trim();

  let best: LauncherEntry | null = null;
  for (const entry of entries) {
    if (!isQuicklink(entry)) continue;
    if (!headMatches(entry, head)) continue;
    const better =
      !best ||
      entry.name.length < best.name.length ||
      (entry.name.length === best.name.length && entry.name < best.name);
    if (better) best = entry;
  }
  if (!best) return null;
  const filled = rest
    ? best.target.replaceAll("{query}", encodeQuery(rest))
    : best.target.replaceAll("{query}", "");
  return { entry: best, query: rest, target: filled };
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

    it("needs a name and a query", () => {
      expect(resolveQuicklink(entries, "gh")).toBeNull();
      expect(resolveQuicklink(entries, "plain hi")).toBeNull();
      expect(resolveQuicklink(entries, "zzz hi")).toBeNull();
    });
  });
}
