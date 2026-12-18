import { useCallback, useLayoutEffect, useMemo, useSyncExternalStore } from "react";
import type { FileHit } from "./types";

type Lookup = (word: string) => Promise<FileHit[] | null>;
export type FileState =
  | { status: "waiting" | "empty" | "missing" | "failed" }
  | { status: "success"; hits: FileHit[] };
const WAITING: FileState = { status: "waiting" };

export function visibleFileWord(word: string | null, view: string, generation: number | null, covered: boolean) {
  return view === "search" && generation !== null && !covered ? word : null;
}

export class FileSearch {
  private current: { word: string; state: FileState } | null = null;
  private timer?: ReturnType<typeof setTimeout>;
  private readonly listeners = new Set<() => void>();

  constructor(private readonly lookup: Lookup) {}

  readonly subscribe = (changed: () => void) => {
    this.listeners.add(changed);
    return () => { this.listeners.delete(changed); };
  };

  private notify() {
    for (const changed of this.listeners) changed();
  }

  // Render against the incoming word, even before its layout effect commits.
  forWord(word: string | null): FileState | null {
    if (!word) return null;
    return this.current?.word === word ? this.current.state : WAITING;
  }

  readonly invalidate = () => this.select(null);

  select(word: string | null) {
    if ((this.current?.word ?? null) === word) return;
    clearTimeout(this.timer);
    this.timer = undefined;
    const request = this.current = word ? { word, state: WAITING } : null;
    if (request) {
      this.timer = setTimeout(async () => {
        this.timer = undefined;
        let state: FileState;
        try {
          const hits = await this.lookup(request.word);
          state = hits === null ? { status: "missing" } :
            hits.length ? { status: "success", hits } : { status: "empty" };
        } catch {
          state = { status: "failed" };
        }
        // A → B → A: the word matches, but the first request no longer owns the view.
        if (this.current !== request) return;
        request.state = state;
        this.notify();
      }, 200);
    }
    this.notify();
  }
}

export function useFileSearch(word: string | null, lookup: Lookup) {
  const files = useMemo(() => new FileSearch(lookup), [lookup]);
  useLayoutEffect(() => {
    files.select(word);
    return files.invalidate;
  }, [files, word]);
  const snapshot = useCallback(() => files.forWord(word), [files, word]);
  const state = useSyncExternalStore(files.subscribe, snapshot);
  return [state, files.invalidate] as const;
}

if (import.meta.vitest) {
  const { it, expect, vi, beforeEach, afterEach } = import.meta.vitest;
  const hit = (name: string): FileHit => ({ name, path: `X:/fixture/${name}`, size: 0, modified: 0 });
  beforeEach(() => { vi.useFakeTimers(); });
  afterEach(() => { vi.useRealTimers(); });

  it("a window reset withdraws accepted hits and stops a pending debounce before the next render", async () => {
    const hits = [hit("previous showing")];
    const lookup = vi.fn(async () => hits);
    const files = new FileSearch(lookup);
    files.select("same");
    await vi.advanceTimersByTimeAsync(200);
    expect(files.forWord("same")).toEqual({ status: "success", hits });
    files.invalidate();
    expect(files.forWord("same")).toEqual({ status: "waiting" });

    files.select("same");
    await vi.advanceTimersByTimeAsync(199);
    files.invalidate();
    await vi.advanceTimersByTimeAsync(1);
    expect(lookup).toHaveBeenCalledTimes(1);
  });

  it("waits for a visible word for 200 ms and keeps Everything's result order", async () => {
    const hits = [hit("z.txt"), hit("a.txt")];
    const lookup = vi.fn(async (_word: string) => hits);
    const files = new FileSearch(lookup);
    files.select("fixture");
    expect(files.forWord("fixture")).toEqual({ status: "waiting" });
    await vi.advanceTimersByTimeAsync(199);
    expect(lookup).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(lookup.mock.calls).toEqual([["fixture"]]);
    expect(files.forWord("fixture")).toEqual({ status: "success", hits });
  });

  it.each([
    ["empty", async (): Promise<FileHit[]> => []],
    ["missing", async (): Promise<null> => null],
    ["failed", async () => { throw new Error("fixture failure"); }],
  ] as const)("distinguishes %s from waiting or usable hits", async (status, lookup) => {
    const files = new FileSearch(lookup);
    files.select("fixture");
    await vi.advanceTimersByTimeAsync(200);
    expect(files.forWord("fixture")).toEqual({ status });
  });

  it("hides accepted hits on the incoming render, before starting the next lookup", async () => {
    const files = new FileSearch(async () => [hit("old")]);
    files.select("one");
    await vi.advanceTimersByTimeAsync(200);
    expect(files.forWord("one")?.status).toBe("success");
    expect(files.forWord("two")).toEqual({ status: "waiting" });
    expect(files.forWord(null)).toBeNull();
    files.select("two");
    expect(files.forWord("one")).toEqual({ status: "waiting" });
    files.select("one");
    expect(files.forWord("one")).toEqual({ status: "waiting" });
  });

  it("cancels the debounce when typing, clearing, covering, switching view or hiding", async () => {
    const lookup = vi.fn(async () => [hit("unused")]);
    const files = new FileSearch(lookup);
    for (const [word, view, generation, covered] of [
      [null, "search", 1, false],
      ["old", "search", 1, true],
      ["old", "history", 1, false],
      ["old", "notes", 1, false],
      ["old", "skills", 1, false],
      ["old", "search", null, false],
    ] as const) {
      files.select(visibleFileWord("old", "search", 1, false));
      await vi.advanceTimersByTimeAsync(199);
      const inactive = visibleFileWord(word, view, generation, covered);
      files.select(inactive);
      expect(files.forWord(inactive)).toBeNull();
      await vi.advanceTimersByTimeAsync(200);
    }
    expect(lookup).not.toHaveBeenCalled();

    files.select("skip");
    await vi.advanceTimersByTimeAsync(199);
    files.select("latest");
    await vi.advanceTimersByTimeAsync(200);
    expect(lookup.mock.calls).toEqual([["latest"]]);
  });

  function pending() {
    let resolve!: (hits: FileHit[]) => void;
    let reject!: (error: Error) => void;
    const promise = new Promise<FileHit[]>((yes, no) => { resolve = yes; reject = no; });
    return { promise, resolve, reject };
  }

  it("ignores slow hits and failures across A → B → A, including after clearing", async () => {
    const first = pending(), middle = pending(), last = pending(), hidden = pending();
    const lookup = vi.fn<Lookup>()
      .mockReturnValueOnce(first.promise).mockReturnValueOnce(middle.promise)
      .mockReturnValueOnce(last.promise).mockReturnValueOnce(hidden.promise);
    const files = new FileSearch(lookup);
    for (const word of ["A", "B", "A"]) {
      files.select(word);
      await vi.advanceTimersByTimeAsync(200);
    }
    first.resolve([hit("old A")]);
    await Promise.resolve();
    expect(files.forWord("A")).toEqual({ status: "waiting" });
    const hits = [hit("new A")];
    last.resolve(hits);
    await Promise.resolve();
    middle.reject(new Error("late failure"));
    await Promise.resolve();
    expect(files.forWord("A")).toEqual({ status: "success", hits });

    files.select("again");
    await vi.advanceTimersByTimeAsync(200);
    files.select(null);
    hidden.resolve([hit("hidden")]);
    await Promise.resolve();
    expect(files.forWord(null)).toBeNull();
    expect(files.forWord("again")).toEqual({ status: "waiting" });
  });
}
