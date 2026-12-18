import type { CalcResult } from "./calculator";
import type { FileHit, LauncherEntry, NoteItem, SearchFallback, SkillItem } from "./types";
import { mergeRows, type ListRow } from "./commands";
import { matchEntries } from "./search";
import { withoutDocked } from "./dock";

export interface LauncherRowsInput {
  noteMode: boolean;
  skillMode: boolean;
  prefix: { kind: "note" | "skill" | "clip"; text: string } | null;
  notes: NoteItem[];
  skills: SkillItem[];
  searchText: string;
  fileActionsBlocked: boolean;
  quicklink: { entry: LauncherEntry; query: string; target: string } | null;
  entries: LauncherEntry[];
  docked: LauncherEntry[];
  calc: CalcResult | null;
  qrText: string | null;
  fileHits: FileHit[] | null;
  fallback: SearchFallback | null;
}

/** Rows shown for the launch view (or the "n "/"s " browse modes): notes or
 * skills while prefixed, otherwise ranked programs plus inline calc, quicklink,
 * QR and file results, with a web-search fallback when nothing real matched. */
export function buildLauncherRows(input: LauncherRowsInput): ListRow[] {
  const {
    noteMode, skillMode, prefix, notes, skills, searchText, fileActionsBlocked,
    quicklink, entries, docked, calc, qrText, fileHits, fallback,
  } = input;
  if (noteMode) {
    return mergeRows(
      { entries: [], notes, allNotes: true },
      prefix ? prefix.text : "",
    ).map((r) => r.row);
  }
  if (skillMode) {
    return mergeRows(
      { entries: [], skills, allSkills: true },
      prefix ? prefix.text : "",
    ).map((r) => r.row);
  }
  // Explicit file searches have no selectable fallback while they have no current hits.
  if (fileActionsBlocked) return [];
  const link = quicklink
    ? { label: `在「${quicklink.entry.name}」里搜索：${quicklink.query}`, target: quicklink.target }
    : null;
  // The launch view starts things: programs, files and URLs, most used on
  // top (pinned first). The built-ins and system commands are reachable by
  // typing their name, the tabs or `c ` / `n ` / `s `, so with nothing
  // typed they stay off the list and the programs get the whole first
  // screen.
  const ranked = withoutDocked(matchEntries(entries, searchText), docked, searchText);
  const matched = mergeRows(
    {
      entries: ranked,
      entriesOnly: !searchText.trim(),
      calc,
      quicklink: link,
      qr: qrText,
      files: fileHits,
    },
    searchText,
  );
  // Nothing to show and a fallback is configured: offer a web search.
  const real = matched.filter((r) => r.row.type !== "command" && r.row.type !== "system");
  if (real.length === 0 && fallback?.enabled && searchText.trim()) {
    matched.push({ row: { type: "search", query: searchText }, score: 0.05, keywordIndex: 0 });
  }
  return matched.map((r) => r.row);
}

if (import.meta.vitest) {
  const { it, expect } = import.meta.vitest;
  const entry = (id: string, name: string): LauncherEntry => ({
    id, kind: "program", name, target: `C:/${id}.exe`, keywords: [],
    pinned: false, useCount: 0,
  });
  const base: LauncherRowsInput = {
    noteMode: false, skillMode: false, prefix: null, notes: [], skills: [],
    searchText: "", fileActionsBlocked: false, quicklink: null, entries: [],
    docked: [], calc: null, qrText: null, fileHits: null, fallback: null,
  };

  it("keeps quicklink above entries and blocks everything while a file query is unresolved", () => {
    const gh = entry("gh", "GitHub");
    const rows = buildLauncherRows({
      ...base,
      entries: [gh, entry("chrome", "Chrome")],
      searchText: "gh tauri",
      quicklink: { entry: gh, query: "tauri", target: "https://github.com/search?q=tauri" },
    });
    expect(rows[0]).toEqual({ type: "quicklink", label: "在「GitHub」里搜索：tauri", target: "https://github.com/search?q=tauri" });
    expect(buildLauncherRows({ ...base, searchText: "f report", fileActionsBlocked: true })).toEqual([]);
  });

  it("adds a web-search fallback only when nothing real matched", () => {
    const fallback: SearchFallback = { enabled: true, engine: "bing", template: "" };
    expect(buildLauncherRows({ ...base, searchText: "zzz", fallback }))
      .toEqual([{ type: "search", query: "zzz" }]);
    expect(buildLauncherRows({ ...base, searchText: "", fallback })).toEqual([]);
    expect(buildLauncherRows({ ...base, searchText: "chrome", entries: [entry("chrome", "Chrome")], fallback }))
      .toHaveLength(1);
  });
}
