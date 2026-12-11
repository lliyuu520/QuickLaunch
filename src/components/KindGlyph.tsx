import type { ReactElement } from "react";
import type { EntryKind } from "../lib/types";

const COMMON = {
  width: 20,
  height: 20,
  viewBox: "0 0 24 24",
  fill: "none",
  stroke: "currentColor",
  strokeWidth: 1.7,
  strokeLinecap: "round" as const,
  strokeLinejoin: "round" as const,
};

/** Inline SVG glyphs for each entry type; used when no icon can be extracted. */
export const GLYPHS: Record<EntryKind, ReactElement> = {
  program: (
    <svg {...COMMON}>
      <rect x="3" y="4" width="18" height="14" rx="2.2" />
      <path d="M3 8h18M8 21h8" />
    </svg>
  ),
  folder: (
    <svg {...COMMON}>
      <path d="M3 7.5A2 2 0 0 1 5 5.5h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
    </svg>
  ),
  file: (
    <svg {...COMMON}>
      <path d="M6 3.5h7.5L19 9v11a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1v-15a1 1 0 0 1 1-1z" />
      <path d="M13.5 3.5V9H19" />
    </svg>
  ),
  url: (
    <svg {...COMMON}>
      <circle cx="12" cy="12" r="8.5" />
      <path d="M3.8 12h16.4M12 3.5c2.4 2.4 3.6 5.3 3.6 8.5s-1.2 6.1-3.6 8.5c-2.4-2.4-3.6-5.3-3.6-8.5S9.6 5.9 12 3.5z" />
    </svg>
  ),
};
