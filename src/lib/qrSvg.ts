import type { QrResult } from "./types";

/** Modules of blank margin around the code. The spec asks for at least 4. */
export const QUIET_ZONE = 4;

/**
 * Turns the row-major "0"/"1" module string into one SVG `<path>` plus the
 * viewBox that includes the quiet zone. Every dark module becomes a 1x1
 * square; adjacent dark modules on the same row are merged into an `hN` run
 * so long codes do not produce tens of thousands of path commands.
 *
 * A single path (rather than one `<rect>` per module) keeps the DOM at two
 * nodes and avoids sub-pixel seams between cells at non-integer DPI scaling.
 */
export function qrSvg(qr: Pick<QrResult, "size" | "modules">): {
  viewBox: string;
  path: string;
} {
  const { size, modules } = qr;
  const side = size + QUIET_ZONE * 2;
  const parts: string[] = [];
  for (let row = 0; row < size; row += 1) {
    const y = row + QUIET_ZONE;
    let column = 0;
    while (column < size) {
      if (modules[row * size + column] !== "1") {
        column += 1;
        continue;
      }
      let run = 1;
      while (column + run < size && modules[row * size + column + run] === "1") {
        run += 1;
      }
      parts.push(`M${column + QUIET_ZONE} ${y}h${run}v1h-${run}z`);
      column += run;
    }
  }
  return { viewBox: `0 0 ${side} ${side}`, path: parts.join("") };
}

/** `canBuildQr`: plain text yes; images, file lists and blank text no. */
export function canBuildQr(clip: { kind: string; text?: string; files?: string[] }): boolean {
  return clip.kind === "text" && !clip.files?.length && Boolean(clip.text?.trim());
}

if (import.meta.vitest) {
  const { describe, it, expect } = import.meta.vitest;

  const sample = (size: number, dark: (index: number) => boolean): QrResult => ({
    size,
    version: 1,
    ecc: "m",
    modules: Array.from({ length: size * size }, (_, index) => (dark(index) ? "1" : "0")).join(""),
    bytes: 0,
    text: "",
  });

  describe("qrSvg", () => {
    it("wraps the matrix in a quiet zone viewBox", () => {
      const qr = sample(21, () => false);
      const { viewBox, path } = qrSvg(qr);
      expect(viewBox).toBe("0 0 29 29");
      expect(path).toBe("");
    });

    it("merges a whole dark row into one horizontal run", () => {
      const qr = sample(21, (index) => Math.floor(index / 21) === 0);
      const { path } = qrSvg(qr);
      // Row 0 starts at the quiet-zone offset and is 21 modules wide.
      expect(path).toBe("M4 4h21v1h-21z");
    });

    it("emits one run per contiguous dark block", () => {
      const qr = sample(21, (index) => {
        const row = Math.floor(index / 21);
        const column = index % 21;
        return row === 0 && (column === 0 || column === 1 || column === 3);
      });
      expect(qrSvg(qr).path).toBe("M4 4h2v1h-2zM7 4h1v1h-1z");
    });

    it("keeps the node count flat as the version grows", () => {
      // A filled 177x177 (version 40) grid: one run per row, not per module.
      const qr = sample(177, () => true);
      expect(qrSvg(qr).path.split("z").length - 1).toBe(177);
    });
  });

  describe("canBuildQr", () => {
    it("accepts plain text only", () => {
      expect(canBuildQr({ kind: "text", text: "hello" })).toBe(true);
      expect(canBuildQr({ kind: "text", text: "  " })).toBe(false);
      expect(canBuildQr({ kind: "text", text: "C:/x", files: ["C:/x"] })).toBe(false);
      expect(canBuildQr({ kind: "image", text: "x" })).toBe(false);
    });
  });
}
