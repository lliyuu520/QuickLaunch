import type { ReactNode } from "react";

/** Splits `text` into plain and highlighted parts for every query word.
 * Case-insensitive; a range is never highlighted twice ("ab" + "bc" in
 * "abcbc"), and the longest word wins where they overlap. */
export function highlightParts(text: string, query: string): { text: string; hit: boolean }[] {
  const words = query
    .trim()
    .toLocaleLowerCase()
    .split(/\s+/)
    .filter(Boolean)
    .sort((a, b) => b.length - a.length);
  if (words.length === 0) return [{ text, hit: false }];

  const lower = text.toLocaleLowerCase();
  // Mark the characters any word covers, then merge runs of the same state.
  const marked = new Array<boolean>(text.length).fill(false);
  for (const word of words) {
    let from = 0;
    while (from <= lower.length - word.length) {
      const at = lower.indexOf(word, from);
      if (at < 0) break;
      for (let i = at; i < at + word.length; i += 1) marked[i] = true;
      from = at + word.length;
    }
  }
  const parts: { text: string; hit: boolean }[] = [];
  let start = 0;
  for (let i = 1; i <= text.length; i += 1) {
    if (i === text.length || marked[i] !== marked[start]) {
      parts.push({ text: text.slice(start, i), hit: marked[start] });
      start = i;
    }
  }
  return parts;
}

/** Renders every query word inside `text` as a highlight. */
export function Highlight({ text, query }: { text: string; query: string }) {
  const parts = highlightParts(text, query);
  if (parts.length === 1 && !parts[0].hit) return <>{text}</>;
  const nodes: ReactNode[] = parts.map((part, index) =>
    part.hit ? <mark key={index}>{part.text}</mark> : <span key={index}>{part.text}</span>,
  );
  return <>{nodes}</>;
}

if (import.meta.vitest) {
  const { describe, it, expect } = import.meta.vitest;
  const marked = (text: string, query: string) =>
    highlightParts(text, query)
      .filter((part) => part.hit)
      .map((part) => part.text);

  describe("highlightParts", () => {
    it("highlights every word, not just the first", () => {
      expect(marked("Visual Studio Code", "stu code")).toEqual(["Stu", "Code"]);
      expect(marked("Visual Studio Code", "vsc")).toEqual([]);
    });

    it("ignores case and never highlights a range twice", () => {
      expect(marked("abAB", "AB")).toEqual(["abAB"]);
      expect(marked("abcbc", "ab bc")).toEqual(["abcbc"]);
      expect(marked("plain", " ")).toEqual([]);
    });
  });
}
