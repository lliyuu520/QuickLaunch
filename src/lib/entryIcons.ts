import { useEffect, useMemo, useState } from "react";
import { api } from "./api";
import type { LauncherEntry } from "./types";

type IconTarget = Pick<LauncherEntry, "id" | "kind" | "target">;
type Resource = Omit<IconTarget, "id">;
type CachedIcon = Resource & { icon: string | null };

function sameResource(a: Resource, b: Resource) {
  return a.kind === b.kind && a.target === b.target;
}

export function planIcons(entries: IconTarget[], cache: ReadonlyMap<string, CachedIcon>) {
  const icons: Record<string, string | null> = {};
  const retained = new Map<string, CachedIcon>();
  const missing: string[] = [];
  for (const entry of entries) {
    const cached = cache.get(entry.id);
    if (cached && sameResource(cached, entry)) {
      icons[entry.id] = cached.icon;
      retained.set(entry.id, cached);
    } else {
      missing.push(entry.id);
    }
  }
  return { icons, retained, missing };
}

function createIconLoader(publish: (cache: Map<string, CachedIcon>) => void) {
  let ready = new Map<string, CachedIcon>();
  let pending = new Map<string, Resource>();
  function commit(next: typeof ready) {
    ready = next;
    publish(next);
  }

  return async (entries: IconTarget[]) => {
    const retained = new Map<string, CachedIcon>();
    const active = new Map<string, Resource>();
    const batch = new Map<string, Resource>();
    for (const entry of entries) {
      const cached = ready.get(entry.id);
      if (cached && sameResource(cached, entry)) {
        retained.set(entry.id, cached);
        continue;
      }
      let request = pending.get(entry.id);
      if (!request || !sameResource(request, entry)) {
        // A fresh object distinguishes even a deleted and re-added identical target.
        request = { kind: entry.kind, target: entry.target };
        batch.set(entry.id, request);
      }
      active.set(entry.id, request);
    }
    pending = active;
    if (retained.size !== ready.size) commit(retained);
    if (!batch.size) return;

    let results: Map<string, string | null> | undefined;
    try {
      const list = await api.loadIcons([...batch.keys()]);
      results = new Map(list.map(({ id, icon }) => [id, icon]));
    } catch {
      // Release failed requests below, without caching null or immediately retrying.
    }
    let next: typeof ready | undefined;
    for (const [id, request] of batch) {
      if (pending.get(id) !== request) continue;
      pending.delete(id);
      if (results) {
        next ??= new Map(ready);
        next.set(id, { ...request, icon: results.get(id) ?? null });
      }
    }
    if (next) commit(next);
  };
}

export function useEntryIcons(entries: LauncherEntry[]) {
  const [cache, setCache] = useState(() => new Map<string, CachedIcon>());
  const [load] = useState(() => createIconLoader(setCache));
  useEffect(() => { void load(entries); }, [entries, load]);
  return useMemo(() => planIcons(entries, cache).icons, [entries, cache]);
}

if (import.meta.vitest) {
  const { it, expect, vi, onTestFinished } = import.meta.vitest;
  type IconList = Awaited<ReturnType<typeof api.loadIcons>>;

  const entry = (id: string): LauncherEntry => ({
    id, kind: "file", target: id, name: id, pinned: false, keywords: [], useCount: 0,
  });

  async function mountIcons() {
    const { act, createElement, StrictMode } = await import("react");
    const { createRoot } = await import("react-dom/client");
    // The probe renders no DOM nodes; a detached event target is enough for its root.
    vi.stubGlobal("window", { HTMLIFrameElement: class {} });
    vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
    const fragment = Object.assign(new EventTarget(), { nodeType: 11, ownerDocument: new EventTarget() });
    const root = createRoot(fragment as unknown as DocumentFragment);
    const requests: { ids?: string[]; resolve: (icons: IconList) => void; reject: (error: Error) => void }[] = [];
    const loader = vi.spyOn(api, "loadIcons").mockImplementation(ids =>
      new Promise((resolve, reject) => requests.push({ ids, resolve, reject })));
    let icons: ReturnType<typeof useEntryIcons> = {};
    function Probe({ entries }: { entries: LauncherEntry[] }) {
      const visible = useEntryIcons(entries);
      useEffect(() => { icons = visible; }, [visible]);
      return null;
    }
    onTestFinished(async () => {
      try { await act(() => root.unmount()); }
      finally { loader.mockRestore(); vi.unstubAllGlobals(); }
    });
    return {
      render: (entries: LauncherEntry[]) => act(() =>
        root.render(createElement(StrictMode, null, createElement(Probe, { entries })))),
      icons: () => icons,
      requests,
      act,
    };
  }

  it("reuses pending icons across stats updates and batches only new IDs", async () => {
    const { render, requests, act, icons } = await mountIcons();
    const [a, b, c, d] = ["a", "b", "c", "d"].map(entry);
    await render([a, b]);
    await render([{ ...a, useCount: 1 }, b]);
    await render([a, b, c, d]);
    expect(requests.map(r => r.ids)).toEqual([["a", "b"], ["c", "d"]]);

    await act(async () => requests[1].resolve([{ id: "c", icon: "C" }]));
    expect(icons()).toEqual({ c: "C", d: null });
    await act(async () => requests[0].resolve([{ id: "a", icon: "A" }, { id: "b", icon: null }]));
    await render([b, { ...a, useCount: 2 }, d, c]);
    expect(icons()).toEqual({ a: "A", b: null, c: "C", d: null });
    expect(requests).toHaveLength(2);
  });

  it("ignores stale results after retargeting or deleting and re-adding the same ID", async () => {
    const { render, requests, act, icons } = await mountIcons();
    const [a, b, c] = ["a", "b", "c"].map(entry);
    const moved = { ...a, target: "new" };
    await render([a, b, c]);
    await render([moved, c]);
    await render([moved, b, c]);
    expect(requests.map(r => r.ids)).toEqual([["a", "b", "c"], ["a"], ["b"]]);

    await act(async () => requests[1].resolve([{ id: "a", icon: "new A" }]));
    await act(async () => requests[0].resolve([
      { id: "a", icon: "old A" }, { id: "b", icon: "old B" }, { id: "c", icon: "C" },
    ]));
    expect(icons()).toEqual({ a: "new A", c: "C" });
    await act(async () => requests[2].resolve([{ id: "b", icon: "new B" }]));
    expect(icons()).toEqual({ a: "new A", b: "new B", c: "C" });

    await render([]);
    await render([b]);
    expect(icons()).toEqual({});
    expect(requests.map(r => r.ids)).toEqual([["a", "b", "c"], ["a"], ["b"], ["b"]]);
  });

  it("retries a rejected batch on the next entries update without releasing a newer request", async () => {
    const { render, requests, act, icons } = await mountIcons();
    const a = entry("a"), b = entry("b");
    const folder = { ...a, kind: "folder" as const };
    await render([a, b]);
    await render([folder, b]);
    await act(async () => requests[0].reject(new Error("icon load failed")));
    expect(icons()).toEqual({});
    expect(requests.map(r => r.ids)).toEqual([["a", "b"], ["a"]]);

    await render([folder, { ...b, useCount: 1 }]);
    expect(requests.map(r => r.ids)).toEqual([["a", "b"], ["a"], ["b"]]);
    await act(async () => {
      requests[1].resolve([{ id: "a", icon: "folder" }]);
      requests[2].resolve([{ id: "b", icon: "retried" }]);
    });
    expect(icons()).toEqual({ a: "folder", b: "retried" });
  });

  it("keeps only current icons and requests new or retargeted entries", () => {
    const cache = new Map<string, CachedIcon>([
      ["a", { kind: "program", target: "old.exe", icon: "old" }],
      ["b", { kind: "file", target: "file.txt", icon: null }],
      ["c", { kind: "url", target: "removed", icon: "stale" }],
    ] as const);
    const next = planIcons([
      { id: "a", kind: "program", target: "new.exe" },
      { id: "b", kind: "file", target: "file.txt" },
      { id: "d", kind: "folder", target: "docs" },
    ], cache);
    expect(next.missing).toEqual(["a", "d"]);
    expect(next.icons).toEqual({ b: null });
  });
}
