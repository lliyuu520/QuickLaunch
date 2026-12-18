import type { api } from "./api";
import type { ClipItem } from "./types";

type Images = ReadonlyMap<string, ClipItem>;
type Readers = Pick<typeof api, "clipThumbnail" | "clipImageFile">;

export function indexClipImages(clips: readonly ClipItem[]): Images {
  const images = new Map<string, ClipItem>();
  for (const clip of clips) if (clip.kind === "image") images.set(clip.id, clip);
  return images;
}

function sameImage(a: ClipItem | undefined, b: ClipItem) {
  return a?.kind === "image" && b.kind === "image" &&
    a.id === b.id && a.file === b.file && a.contentHash === b.contentHash &&
    a.width === b.width && a.height === b.height;
}

type Kind = "thumb" | "full";
interface Entry {
  item: ClipItem;
  thumb?: string;
  pending: Partial<Record<Kind, Promise<void>>>;
}

export class ClipMediaCache {
  private live: Images = new Map();
  private readonly entries = new Map<string, Entry>();
  private full?: { entry: Entry; url?: string };

  constructor(private readonly io: Readers, private readonly changed: () => void) {}

  retain(live: Images) {
    this.live = live;
    for (const [id, entry] of this.entries) {
      if (sameImage(live.get(id), entry.item)) continue;
      this.entries.delete(id);
      if (this.full?.entry === entry) this.full = undefined;
    }
  }

  thumbnails(live: Images) {
    const urls: Record<string, string> = Object.create(null);
    for (const [id, entry] of this.entries) {
      if (entry.thumb !== undefined && sameImage(live.get(id), entry.item)) urls[id] = entry.thumb;
    }
    return urls;
  }

  imageFor(item?: ClipItem) {
    return item && this.full && sameImage(this.full.entry.item, item) ? this.full.url : undefined;
  }

  private entry(item: ClipItem) {
    let entry = this.entries.get(item.id);
    if (!entry) {
      entry = { item, pending: {} };
      this.entries.set(item.id, entry);
    }
    return entry;
  }

  needThumb(item: ClipItem) {
    if (!sameImage(this.live.get(item.id), item)) return;
    const entry = this.entry(item);
    if (entry.thumb !== undefined) return;
    return entry.pending.thumb ??= this.load(entry, "thumb", this.io.clipThumbnail(item.id));
  }

  needImage(id: string) {
    const item = this.live.get(id);
    if (!item?.file) return;
    const entry = this.entry(item);
    if (this.full?.entry !== entry) this.full = { entry };
    if (this.full.url !== undefined) return;
    return entry.pending.full ??= this.load(entry, "full", this.io.clipImageFile(item.file, true));
  }

  private async load(entry: Entry, kind: Kind, request: Promise<string>) {
    let url: string;
    try {
      url = await request;
    } catch {
      // Keep the placeholder. Only a new viewport entry or preview retries.
      return;
    } finally {
      delete entry.pending[kind];
    }
    if (this.entries.get(entry.item.id) !== entry) return;
    if (kind === "thumb") entry.thumb = url;
    else if (this.full?.entry === entry) this.full.url = url;
    else return;
    this.changed();
  }
}

if (import.meta.vitest) {
  const { it, expect, vi } = import.meta.vitest;
  const picture = (id: string): ClipItem => ({
    id, kind: "image", file: `${id}.png`, contentHash: "v1",
    width: 10, height: 10, pinned: false, createdAt: 1, source: "",
  });
  const readers = () => ({
    clipThumbnail: vi.fn(async (id: string) => `thumb:${id}`),
    clipImageFile: vi.fn(async (file: string, _full: boolean) => `original:${file}`),
  });

  it("only reads a requested thumbnail, once across pending and completed requests", async () => {
    const io = readers();
    const cache = new ClipMediaCache(io, () => {});
    const a = picture("a");
    const text: ClipItem = { ...picture("text"), kind: "text" };
    cache.retain(indexClipImages([a, picture("offscreen"), text]));
    await cache.needThumb(text);
    expect(io.clipThumbnail).not.toHaveBeenCalled();

    const first = cache.needThumb(a);
    const refreshed = { ...a, pinned: true };
    const live = indexClipImages([refreshed, picture("offscreen")]);
    cache.retain(live);
    await Promise.all([first, cache.needThumb(refreshed)]);
    await cache.needThumb(refreshed);
    expect(cache.thumbnails(live)).toEqual({ a: "thumb:a" });
    expect(io.clipThumbnail.mock.calls).toEqual([["a"]]);
    expect(io.clipImageFile).not.toHaveBeenCalled();
  });

  it("shares preview reads, but keeps only the most recently requested original", async () => {
    const io = readers();
    const cache = new ClipMediaCache(io, () => {});
    const a = picture("a"), b = picture("b");
    cache.retain(indexClipImages([a, b]));
    expect(cache.imageFor(a)).toBeUndefined();
    expect(io.clipImageFile).not.toHaveBeenCalled();

    const first = cache.needImage(a.id);
    const second = cache.needImage(b.id);
    await Promise.all([first, second, cache.needImage(a.id)]);
    expect(cache.imageFor()).toBeUndefined(); // closed
    await cache.needImage(a.id);
    expect(cache.imageFor(a)).toBe("original:a.png");
    expect(cache.imageFor(b)).toBeUndefined();
    expect(io.clipImageFile.mock.calls).toEqual([["a.png", true], ["b.png", true]]);

    await cache.needImage(b.id);
    expect(cache.imageFor(b)).toBe("original:b.png");
    expect(cache.imageFor(a)).toBeUndefined();
    await cache.needImage(a.id);
    expect(io.clipImageFile.mock.calls.slice(2)).toEqual([["b.png", true], ["a.png", true]]);
    expect(io.clipThumbnail).not.toHaveBeenCalled();
  });

  it("leaves failed reads idle until the row or preview requests them again", async () => {
    const io = readers();
    io.clipThumbnail.mockRejectedValueOnce(new Error("not available"));
    io.clipImageFile.mockRejectedValueOnce(new Error("not available"));
    const cache = new ClipMediaCache(io, () => {});
    const a = picture("a");
    const live = indexClipImages([a]);
    cache.retain(live);
    await Promise.all([cache.needThumb(a), cache.needImage(a.id)]);
    expect(cache.thumbnails(live)).toEqual({});
    expect(cache.imageFor(a)).toBeUndefined();
    expect(io.clipThumbnail).toHaveBeenCalledTimes(1);
    expect(io.clipImageFile).toHaveBeenCalledTimes(1);

    await Promise.all([cache.needThumb(a), cache.needImage(a.id)]);
    expect(cache.thumbnails(live)).toEqual({ a: "thumb:a" });
    expect(cache.imageFor(a)).toBe("original:a.png");
  });

  it.each([{ file: "replacement.png" }, { contentHash: "v2" }, { width: 5, height: 20 }])(
    "hides replaced media even before committing the new history (%o)", async (change) => {
      const io = readers();
      io.clipThumbnail.mockResolvedValueOnce("old").mockResolvedValueOnce("new");
      io.clipImageFile.mockResolvedValueOnce("old full").mockResolvedValueOnce("new full");
      const cache = new ClipMediaCache(io, () => {});
      const a = picture("a");
      cache.retain(indexClipImages([a]));
      await Promise.all([cache.needThumb(a), cache.needImage(a.id)]);
      expect(cache.imageFor(a)).toBe("old full");

      const replacement = { ...a, ...change };
      const next = indexClipImages([replacement]);
      expect(cache.thumbnails(next)).toEqual({});
      expect(cache.imageFor(replacement)).toBeUndefined();
      cache.retain(next);
      await cache.needThumb(a); // stale row
      expect(io.clipThumbnail).toHaveBeenCalledTimes(1);
      await Promise.all([cache.needThumb(replacement), cache.needImage(replacement.id)]);
      expect(cache.thumbnails(next)).toEqual({ a: "new" });
      expect(cache.imageFor(replacement)).toBe("new full");
    },
  );

  it.each(["delete", "clear"])("ignores late reads after %s, even if the same ID comes back", async (action) => {
    let finish!: (url: string) => void;
    const delayed = new Promise<string>((resolve) => { finish = resolve; });
    const io = readers();
    io.clipThumbnail.mockReturnValueOnce(delayed);
    io.clipImageFile.mockReturnValueOnce(delayed);
    const cache = new ClipMediaCache(io, () => {});
    const a = picture("a"), b = picture("b");
    const live = indexClipImages([a, b]);
    cache.retain(live);
    const stale = Promise.all([cache.needThumb(a), cache.needImage(a.id)]);
    cache.retain(indexClipImages(action === "clear" ? [] : [b]));
    await Promise.all([cache.needThumb(a), cache.needImage(a.id)]); // detached row
    expect(io.clipThumbnail).toHaveBeenCalledTimes(1);
    expect(io.clipImageFile).toHaveBeenCalledTimes(1);

    cache.retain(live);
    await Promise.all([cache.needThumb(a), cache.needImage(a.id)]);
    finish("stale");
    await stale;
    expect(cache.thumbnails(live)).toEqual({ a: "thumb:a" });
    expect(cache.imageFor(a)).toBe("original:a.png");
  });
}
