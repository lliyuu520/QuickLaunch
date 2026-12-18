import data from "./pinyin-data.json";

// Generated from pypinyin 0.55.0 (MIT), see /pypinyin-LICENSE.txt.
const readings = data.split(" ");
const names = new WeakMap<{ name: string }, { name: string; parts: string[][] }>();

function pinyinParts(entry: { name: string }): string[][] {
  const cached = names.get(entry);
  if (cached?.name === entry.name) return cached.parts;

  let hasHan = false;
  const aliases: string[][] = [];
  for (const char of entry.name.toLowerCase()) {
    const row = readings[char.codePointAt(0)! - 0x4e00];
    if (row) {
      hasHan = true;
      aliases.push(row.split("/"));
    } else if (/[\p{L}\p{N}]/u.test(char)) {
      aliases.push([char]);
    }
  }
  const parts = hasHan ? aliases : [];
  names.set(entry, { name: entry.name, parts });
  return parts;
}

/** Match a full-pinyin or initials prefix without expanding polyphonic combinations. */
export function matchesPinyin(entry: { name: string }, query: string): boolean {
  if (!/^[a-z0-9]+$/.test(query)) return false;
  const parts = pinyinParts(entry);
  return matchesPrefix(parts, query, false) || matchesPrefix(parts, query, true);
}

function matchesPrefix(parts: string[][], query: string, initials: boolean): boolean {
  let offsets = new Set([0]);
  for (const readings of parts) {
    const next = new Set<number>();
    for (const offset of offsets) {
      for (const reading of readings) {
        const segment = initials ? reading[0] : reading;
        if (segment.startsWith(query.slice(offset))) return true;
        if (query.startsWith(segment, offset)) next.add(offset + segment.length);
      }
    }
    if (next.size === 0) return false;
    offsets = next;
  }
  return false;
}
