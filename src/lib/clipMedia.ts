import { useCallback, useEffect, useLayoutEffect, useMemo, useReducer, useState } from "react";
import { api } from "./api";
import { ClipMediaCache, indexClipImages } from "./clipMediaCache";
import type { ClipItem } from "./types";

export function useClipMedia(clips: ClipItem[], preview?: ClipItem) {
  const [revision, changed] = useReducer((n: number) => n + 1, 0);
  const [cache] = useState(() => new ClipMediaCache(api, changed));
  const live = useMemo(() => indexClipImages(clips), [clips]);
  // Render against the incoming history; evict only after React commits it.
  const thumbs = useMemo(() => cache.thumbnails(live), [cache, live, revision]);
  useLayoutEffect(() => { cache.retain(live); }, [cache, live]);

  const needThumb = useCallback((item: ClipItem) => { void cache.needThumb(item); }, [cache]);
  const target = preview?.kind === "image" ? live.get(preview.id) : undefined;
  const { id, file, contentHash, width, height } = target ?? {};
  useEffect(() => {
    if (id !== undefined && file) void cache.needImage(id);
  }, [cache, id, file, contentHash, width, height]);

  return { thumbs, needThumb, image: cache.imageFor(target) };
}

/** The sequence number is meaningful only for the same first row. */
export function useClipboardCurrent(id?: string) {
  const [matches, setMatches] = useState<string | null>(null);
  useEffect(() => {
    setMatches(null);
    if (!id) return;
    let disposed = false;
    let timer: number | undefined;
    let sequence: number | undefined;
    const check = async () => {
      try {
        const result = await api.clipboardCurrent(id, sequence);
        if (!disposed && result) {
          sequence = result[0];
          setMatches(result[1] ? id : null);
        }
      } catch {
        sequence = undefined;
      } finally {
        if (!disposed) timer = window.setTimeout(check, 2000);
      }
    };
    void check();
    return () => {
      disposed = true;
      window.clearTimeout(timer);
    };
  }, [id]);
  return matches === id;
}
