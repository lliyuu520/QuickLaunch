import { useCallback, useLayoutEffect, useRef, useState, type ReactElement } from "react";

const WINDOW_THRESHOLD = 40;
const OVERSCAN = 4;

/** Keep normal list layout (including padding and any footer). Only skipped
 * rows use the height estimate; mounted options keep their own CSS sizes. */
export function useVisibleRows<T>(
  items: T[],
  activeIndex: number,
  rowHeight: number,
  scrollOwner: "list" | "parent",
) {
  const listRef = useRef<HTMLUListElement>(null);
  const windowed = items.length > WINDOW_THRESHOLD;
  const [range, setRange] = useState(() => ({
    start: Math.max(0, activeIndex - OVERSCAN),
    end: Math.max(0, activeIndex) + OVERSCAN + 1,
  }));

  const measure = useCallback(() => {
    const list = listRef.current;
    const viewport = scrollOwner === "parent" ? list?.parentElement : list;
    if (!windowed || !viewport) return;
    const top = viewport.scrollTop;
    const start = Math.max(0, Math.floor(top / rowHeight) - OVERSCAN);
    const end = Math.ceil((top + viewport.clientHeight) / rowHeight) + OVERSCAN;
    setRange((prev) => prev.start === start && prev.end === end ? prev : { start, end });
  }, [windowed, rowHeight, scrollOwner]);

  useLayoutEffect(() => {
    const list = listRef.current;
    const viewport = scrollOwner === "parent" ? list?.parentElement : list;
    if (!windowed || !viewport) return;
    measure();
    viewport.addEventListener("scroll", measure, { passive: true });
    const observer = new ResizeObserver(measure);
    observer.observe(viewport);
    return () => {
      viewport.removeEventListener("scroll", measure);
      observer.disconnect();
    };
  }, [windowed, scrollOwner, measure]);

  const revealActive = useCallback(() => {
    listRef.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
    // Fill the new viewport before paint, even after a wrap to the opposite end.
    measure();
  }, [measure]);

  function renderRows(render: (item: T, index: number) => ReactElement) {
    if (!windowed) return items.map(render);
    const rows: ReactElement[] = [];
    let next = 0;
    function skipTo(index: number) {
      if (index > next) {
        rows.push(<li key={`gap-${next}`} aria-hidden="true" style={{ height: (index - next) * rowHeight }} />);
      }
    }
    function add(index: number) {
      skipTo(index);
      rows.push(render(items[index], index));
      next = index + 1;
    }

    // The input's aria-activedescendant must still exist during manual scroll.
    // Keep that one option in order without rendering the entire intervening gap.
    const start = Math.min(range.start, items.length);
    const end = Math.min(range.end, items.length);
    if (activeIndex >= 0 && activeIndex < start) add(activeIndex);
    for (let index = start; index < end; index++) add(index);
    if (activeIndex >= end && activeIndex < items.length) add(activeIndex);
    skipTo(items.length);
    return rows;
  }

  return {
    listProps: { ref: listRef, style: windowed ? { overflowAnchor: "none" as const } : undefined },
    size: windowed ? items.length : undefined,
    revealActive,
    renderRows,
  };
}
