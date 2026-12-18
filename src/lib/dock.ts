import type { LauncherEntry } from "./types";
import { compareUsage, type Ranked } from "./search";

/** Alt digits in the visual order of the fixed 2×5 dock. */
export const DOCK_SHORTCUT_KEYS = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"] as const;
export const DOCK_SLOTS = DOCK_SHORTCUT_KEYS.length;

/** Resolve a shortcut against the slots on screen, without moving focus. */
export function dockShortcut(
  entries: LauncherEntry[],
  event: Pick<KeyboardEvent, "key" | "altKey" | "ctrlKey" | "shiftKey" | "metaKey" | "repeat">,
): LauncherEntry | undefined {
  if (!event.altKey || event.ctrlKey || event.shiftKey || event.metaKey || event.repeat) return undefined;
  const slot = DOCK_SHORTCUT_KEYS.findIndex((key) => key === event.key);
  return slot < 0 ? undefined : entries[slot];
}

/** The programs shown in the dock: pinned ones, most used first. */
export function dockEntries(entries: LauncherEntry[], slots: number = DOCK_SLOTS): LauncherEntry[] {
  return entries
    .filter((entry) => entry.pinned && entry.kind === "program")
    .sort(compareUsage)
    .slice(0, slots);
}

/** Only hide visible dock entries, and only while the query is empty. */
export function withoutDocked(
  ranked: Ranked[],
  docked: LauncherEntry[],
  query: string,
): Ranked[] {
  if (query.trim() || docked.length === 0) return ranked;
  const dockIds = new Set(docked.map((entry) => entry.id));
  return ranked.filter(({ item }) => !dockIds.has(item.id));
}

if (import.meta.vitest) {
  const { describe, it, expect } = import.meta.vitest;
  const entry = (id: string, over: Partial<LauncherEntry> = {}): LauncherEntry => ({
    id,
    kind: "program",
    name: id,
    target: "C:\\x",
    keywords: [],
    pinned: false,
    useCount: 0,
    ...over,
  });

  describe("dockEntries", () => {
    it("keeps only pinned programs, most used first, up to the slot count", () => {
      const entries = [
        entry("a", { pinned: true, useCount: 2 }),
        entry("b", { pinned: false, useCount: 9 }),
        entry("c", { pinned: true, useCount: 5 }),
      ];
      expect(dockEntries(entries).map((item) => item.id)).toEqual(["c", "a"]);
      expect(dockEntries(entries, 1).map((item) => item.id)).toEqual(["c"]);
      expect(dockEntries([entry("x")])).toEqual([]);
    });

    it("leaves pinned non-programs and overflow programs in the ordinary list", async () => {
      const { search } = await import("./search");
      const entries = [
        entry("folder", { kind: "folder", pinned: true, useCount: 9 }),
        entry("file", { kind: "file", pinned: true, useCount: 8 }),
        entry("url", { kind: "url", pinned: true, useCount: 7 }),
        entry("overflow", { pinned: true, useCount: 1 }),
        entry("visible", { pinned: true, useCount: 2 }),
      ];
      const shown = dockEntries(entries, 1);
      expect(shown.map((item) => item.id)).toEqual(["visible"]);
      expect(withoutDocked(search(entries, ""), shown, "").map((r) => r.item.id)).toEqual([
        "folder", "file", "url", "overflow",
      ]);
    });
  });

  it("keeps program ranking consistent across the dock, search and merged rows", async () => {
    const { matchEntries, search } = await import("./search");
    const { mergeRows } = await import("./commands");
    const pinned = { name: "Tool B", pinned: true, useCount: 2 };
    const entries = [
      entry("popular", { name: "Tool A", useCount: 99 }),
      entry("b", pinned),
      entry("exact", { name: "Tool" }),
      entry("recent", { ...pinned, lastUsedAt: 3 }),
      entry("a", pinned),
      entry("frequent", { ...pinned, useCount: 4 }),
      entry("name", { ...pinned, name: "Tool A" }),
    ];
    const orderedPins = ["frequent", "recent", "name", "a", "b"];
    expect(dockEntries(entries).map((item) => item.id)).toEqual(orderedPins);
    for (const [query, expected] of [
      ["", [...orderedPins, "popular", "exact"]],
      ["tool", ["exact", ...orderedPins, "popular"]],
    ] as const) {
      expect(search(entries, query).map((r) => r.item.id)).toEqual(expected);
      const rows = mergeRows({ entries: matchEntries(entries, query), entriesOnly: true }, query);
      expect(rows.flatMap(({ row }) => row.type === "entry" ? [row.entry.id] : [])).toEqual(expected);
    }
  });

  describe("dockShortcut", () => {
    const chord = { key: "1", altKey: true, ctrlKey: false, shiftKey: false, metaKey: false, repeat: false };
    const shown = Array.from({ length: 10 }, (_, i) => entry(`slot-${i}`, { pinned: true, useCount: i }));

    it("maps Alt+1 through Alt+0 to the supplied visible order", () => {
      expect(Array.from("1234567890", (key) => dockShortcut(shown, { ...chord, key }))).toEqual(shown);
    });

    it("leaves empty slots, other keys, modified chords and repeats unhandled", () => {
      expect(dockShortcut([], chord)).toBeUndefined();
      expect(dockShortcut(shown.slice(0, 9), { ...chord, key: "0" })).toBeUndefined();
      for (const change of [
        { altKey: false }, { ctrlKey: true }, { shiftKey: true }, { metaKey: true }, { repeat: true },
        { key: "Tab" }, { key: "" }, { key: "12" },
      ]) {
        expect(dockShortcut(shown, { ...chord, ...change })).toBeUndefined();
      }
    });
  });

  describe("withoutDocked", () => {
    const ranked = ["a", "b", "c"].map((id) => ({ item: entry(id), score: 0, keywordIndex: 0 }));

    it("drops the docked programs from an unqueried list", () => {
      expect(withoutDocked(ranked, [entry("a")], "").map((r) => r.item.id)).toEqual(["b", "c"]);
    });

    it("keeps everything when a query is typed", () => {
      expect(withoutDocked(ranked, [entry("a")], "a").map((r) => r.item.id)).toEqual([
        "a",
        "b",
        "c",
      ]);
    });

    it("does not list any program twice when all matches are in the dock", async () => {
      const { search } = await import("./search");
      const entries = ["tool a", "tool b"].map((id) => entry(id, { pinned: true }));
      const shown = dockEntries(entries);
      expect(withoutDocked(search(entries, ""), shown, "")).toEqual([]);
      expect(withoutDocked(search(entries, "tool"), shown, "tool").map((r) => r.item.id)).toEqual([
        "tool a", "tool b",
      ]);
    });
  });
}
