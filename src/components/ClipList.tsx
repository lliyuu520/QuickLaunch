import { memo, useCallback, useEffect, useLayoutEffect, useRef, type ReactElement } from "react";
import type { ClipItem } from "../lib/types";
import { cx } from "../lib/dom";
import { clipColor, clipPreview, clipSubtitle, relativeTime, sourceLabel } from "../lib/clips";
import { canBuildQr } from "../lib/qrSvg";
import { Highlight } from "./Highlight";
import { useVisibleRows } from "./VisibleRows";

/** Fixed height of .clip in styles.css, including padding and borders. */
const CLIP_HEIGHT = 52;

/** Text longer than this collapses in the list and expands on demand. */
const LONG_TEXT = 220;

// The scroll-into-view effect only follows keyboard moves; scrolling with the
// wheel changes the active row under the cursor, and animating that row into
// place would fight the wheel.
const HOVER_MS = 260;
/** The scrollbar overlays the list; hover inside this band counts as the bar. */
const SCROLLBAR = 10;

const COMMON = {
  width: 16,
  height: 16,
  viewBox: "0 0 24 24",
  fill: "none",
  stroke: "currentColor",
  strokeWidth: 1.7,
  strokeLinecap: "round" as const,
  strokeLinejoin: "round" as const,
};

const GLYPHS: Record<ClipItem["kind"], ReactElement> = {
  text: (
    <svg {...COMMON}>
      <path d="M5 6h14M5 10h14M5 14h9" />
    </svg>
  ),
  image: (
    <svg {...COMMON}>
      <rect x="3.5" y="4.5" width="17" height="15" rx="2" />
      <circle cx="9" cy="10" r="1.6" />
      <path d="M4.5 17l5-5 4 4 2-2 4 4" />
    </svg>
  ),
};

export const PIN_GLYPH = (
  <svg {...COMMON}>
    <path d="M9 4h6l-1 5 3 3v2H7v-2l3-3z" />
    <path d="M12 14v6" />
  </svg>
);

/** A mini QR code: three finder squares and a few data dots. */
export const QR_GLYPH = (
  <svg {...COMMON} width={14} height={14}>
    <rect x="4" y="4" width="6" height="6" rx="0.8" />
    <rect x="14" y="4" width="6" height="6" rx="0.8" />
    <rect x="4" y="14" width="6" height="6" rx="0.8" />
    <path d="M14 14h2v2h-2zM18 14h2v2h-2zM14 18h2v2h-2z" fill="currentColor" stroke="none" />
  </svg>
);

interface Props {
  items: ClipItem[];
  /** 96px row thumbnails, keyed by item id. */
  images: Record<string, string>;
  /** Request a missing thumbnail as the row approaches the viewport. */
  onNeedThumb?: (item: ClipItem) => void;
  activeIndex: number;
  query: string;
  /** The clipboard already holds the newest item. */
  current: boolean;
  onHover: (index: number) => void;
  onPaste: (item: ClipItem) => void;
  onCopy: (item: ClipItem) => void;
  onPin: (item: ClipItem) => void;
  onDelete: (item: ClipItem) => void;
  /** "存为便签" for text items; omitted when not offered. */
  onSaveNote?: (item: ClipItem) => void;
  /** "生成二维码" for plain text items (not images or file lists). */
  onQr?: (item: ClipItem) => void;
  /** Opens the full text / full-size image preview. */
  onPreview: (item: ClipItem) => void;
}

/** One row of the history; memoised on its visible content, so moving the
 * highlight or an unchanged background poll only touches the rows that
 * actually changed. */
const ClipRow = memo(
  function ClipRow({
    item,
    image,
    onNeedThumb,
    index,
    size,
    active,
    preview,
    subtitle,
    long,
    swatch,
    query,
    label,
    time,
    onHover,
    onPaste,
    onCopy,
    onPin,
    onDelete,
    onSaveNote,
    onQr,
    onPreview,
  }: {
    item: ClipItem;
    image?: string;
    onNeedThumb?: Props["onNeedThumb"];
    index: number;
    size?: number;
    active: boolean;
    preview: string;
    subtitle: string;
    long: boolean;
    swatch: string | null;
    query: string;
    label: string;
    time: string;
    onHover: (index: number) => void;
    onPaste: (item: ClipItem) => void;
    onCopy: (item: ClipItem) => void;
    onPin: (item: ClipItem) => void;
    onDelete: (item: ClipItem) => void;
    onSaveNote?: (item: ClipItem) => void;
    onQr?: (item: ClipItem) => void;
    onPreview: (item: ClipItem) => void;
  }) {
    // Mounted is not necessarily near: short lists keep every option, and
    // aria-activedescendant keeps the selected one even after manual scrolling.
    const watchThumb = useCallback((row: HTMLLIElement | null) => {
      if (!row || !onNeedThumb || item.kind !== "image" || image) return;
      let watching = true;
      const observer = new IntersectionObserver((entries) => {
        // Keep watching a missing image: leaving and re-entering retries a failed read.
        if (watching && entries.at(-1)?.isIntersecting) onNeedThumb(item);
      }, { root: row.parentElement, rootMargin: `${2 * CLIP_HEIGHT}px 0px` });
      observer.observe(row);
      return () => {
        watching = false;
        observer.disconnect();
      };
    }, [image, item, onNeedThumb]);

    return (
      <li
        ref={watchThumb}
        id={`clip-${item.id}`}
        role="option"
        aria-selected={active}
        aria-posinset={size ? index + 1 : undefined}
        aria-setsize={size}
        className={cx("clip", active && "is-active", item.pinned && "is-pinned", item.files && "is-files")}
        onMouseMove={(event) => {
          if (active) return;
          // Moving the scrollbar must not steal the highlight.
          const list = event.currentTarget.parentElement;
          if (!list || event.clientX >= list.getBoundingClientRect().right - SCROLLBAR) return;
          onHover(index);
        }}
        onMouseDown={(event) => event.preventDefault()}
      onDoubleClick={() => onPaste(item)}
    >
      <span className="clip-icon" aria-hidden="true">
        {item.files?.length ? (
          <svg {...COMMON}>
            <path d="M3.5 7.5h6l1.8 2h9.2v9H3.5z" />
          </svg>
        ) : item.kind === "image" && image ? (
          <img
            src={image}
            alt=""
            draggable={false}
            title="查看大图"
            onClick={(event) => {
              event.stopPropagation();
              onPreview(item);
            }}
          />
        ) : (
          GLYPHS[item.kind]
        )}
      </span>
      <span className="clip-main">
        {swatch && (
          <span className="clip-swatch" style={{ background: swatch }} title={swatch} aria-label={`颜色 ${swatch}`} />
        )}
        <span
          className={cx("clip-preview", `is-${item.kind}`, long && "is-long")}
          title={long ? "点击展开完整内容" : undefined}
          onClick={(event) => {
            if (long) {
              event.stopPropagation();
              onPreview(item);
            }
          }}
        >
          {item.kind === "image" ? (
            preview
          ) : query.trim() ? (
            <Highlight text={preview || "（空白文本）"} query={query} />
          ) : (
            preview || "（空白文本）"
          )}
        </span>
        <span className="clip-meta">
          <span>{label}</span>
          <span aria-hidden="true">·</span>
          <span>{time}</span>
          {subtitle && (
            <>
              <span aria-hidden="true">·</span>
              <span>{subtitle}</span>
            </>
          )}
        </span>
      </span>
      {item.pinned && (
        <span className="clip-pin" title="已固定" aria-label="已固定">
          {PIN_GLYPH}
        </span>
      )}
      {/* Actions live on the active row so a mouse user never has to
          guess, and stay visible instead of hiding behind hover. */}
      <span className={cx("clip-actions", active && "is-visible")}>
        <button
          type="button"
          className="button ghost small"
          tabIndex={-1}
          onMouseDown={(event) => event.preventDefault()}
          onClick={() => onPaste(item)}
        >
          粘贴
        </button>
        <button
          type="button"
          className="button ghost small"
          tabIndex={-1}
          onMouseDown={(event) => event.preventDefault()}
          onClick={() => onCopy(item)}
        >
          复制
        </button>
        {onSaveNote && item.kind === "text" && (
          <button
            type="button"
            className="button ghost small"
            tabIndex={-1}
            title="存为便签 (Ctrl+N)"
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => onSaveNote(item)}
          >
            存为便签
          </button>
        )}
        {onQr && canBuildQr(item) && (
          <button
            type="button"
            className="button ghost small icon-only"
            tabIndex={-1}
            title="生成二维码"
            aria-label="生成二维码"
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => onQr(item)}
          >
            {QR_GLYPH}
          </button>
        )}
        <button
          type="button"
          className="button ghost small"
          tabIndex={-1}
          aria-pressed={item.pinned}
          title={item.pinned ? "取消固定 (Ctrl+P)" : "固定 (Ctrl+P)"}
          onMouseDown={(event) => event.preventDefault()}
          onClick={() => onPin(item)}
        >
          固定
        </button>
        <button
          type="button"
          className="button ghost small danger-text"
          tabIndex={-1}
          title="删除 (Delete)"
          onMouseDown={(event) => event.preventDefault()}
          onClick={() => onDelete(item)}
        >
          删除
        </button>
      </span>
    </li>
    );
  },
  // Filtering and pinning also change the hover target and ARIA position.
  (a, b) =>
    a.item === b.item &&
    a.index === b.index &&
    a.size === b.size &&
    a.image === b.image &&
    a.onNeedThumb === b.onNeedThumb &&
    a.active === b.active &&
    a.preview === b.preview &&
    a.subtitle === b.subtitle &&
    a.long === b.long &&
    a.swatch === b.swatch &&
    a.query === b.query &&
    a.label === b.label &&
    a.time === b.time,
);

/** Clipboard history list: one row per copy, keyboard-driven like the results. */
export function ClipList({
  items,
  images,
  onNeedThumb,
  activeIndex,
  query,
  current,
  onHover,
  onPaste,
  onCopy,
  onPin,
  onDelete,
  onSaveNote,
  onQr,
  onPreview,
}: Props) {
  const { listProps, size, revealActive, renderRows } = useVisibleRows(items, activeIndex, CLIP_HEIGHT, "list");

  const wheelUntil = useRef(0);
  // Hover is coalesced to one highlight change per frame, so a fast mouse (or
  // a wheel-driven row change) cannot queue up renders.
  const pendingHover = useRef<number | null>(null);
  const hoverFrame = useRef(0);
  useEffect(() => () => cancelAnimationFrame(hoverFrame.current), []);
  const queueHover = (index: number) => {
    pendingHover.current = index;
    if (hoverFrame.current) return;
    hoverFrame.current = requestAnimationFrame(() => {
      hoverFrame.current = 0;
      const next = pendingHover.current;
      if (next !== null) onHover(next);
    });
  };

  useLayoutEffect(() => {
    // Suppress wheel-driven hover, not a keyboard jump right after a wheel.
    const hovered = !hoverFrame.current && pendingHover.current === activeIndex;
    pendingHover.current = null;
    if (hovered && performance.now() < wheelUntil.current) return;
    revealActive();
  }, [activeIndex, items.length, revealActive]);

  if (items.length === 0) {
    return (
      <div className="empty clipboard-empty">
        <p className="empty-title">{query.trim() ? `没有匹配「${query.trim()}」的剪贴内容` : "还没有剪贴内容"}</p>
        <p className="empty-hint">
          {query.trim()
            ? "搜索匹配文本内容与图片的来源应用，类型筛选见下方。"
            : "在任何程序里复制文字或截图后，它们会出现在这里；按 Ctrl+P 可固定常用内容。"}
        </p>
      </div>
    );
  }

  return (
    <ul
      id="clips"
      className="clip-list"
      {...listProps}
      role="listbox"
      aria-label="剪贴板历史"
      onWheel={() => {
        wheelUntil.current = performance.now() + HOVER_MS;
      }}
    >
      {renderRows((item, index) => {
        const label = sourceLabel(item.source);
        const time = relativeTime(item.createdAt);
        return (
          <ClipRow
            key={item.id}
            item={item}
            image={item.kind === "image" ? images[item.id] : undefined}
            onNeedThumb={onNeedThumb}
            index={index}
            size={size}
            active={index === activeIndex}
            preview={clipPreview(item)}
            subtitle={clipSubtitle(item)}
            long={item.kind === "text" && (item.text ?? "").length > LONG_TEXT}
            swatch={item.kind === "text" && !item.files ? clipColor(item) : null}
            query={query}
            label={label}
            time={time}
            onHover={queueHover}
            onPaste={onPaste}
            onCopy={onCopy}
            onPin={onPin}
            onDelete={onDelete}
            onSaveNote={onSaveNote}
            onQr={onQr}
            onPreview={onPreview}
          />
        );
      })}
      <li className="clip-list-tail" aria-hidden="true">
        {current ? "剪贴板内容与最新一条相同" : "复制内容会自动出现在这里"}
      </li>
    </ul>
  );
}

if (import.meta.vitest) {
  const { it, expect } = import.meta.vitest;

  it("keeps history position, cached thumbnail and footer when only nearby clips are mounted", async () => {
    const { renderToStaticMarkup } = await import("react-dom/server");
    const items = Array.from({ length: 300 }, (_, i): ClipItem => ({
      id: String(i), kind: "image", width: 10, height: 10, pinned: false, createdAt: 0, source: "",
    }));
    const noop = () => {};
    const render = (items: ClipItem[], activeIndex: number) => renderToStaticMarkup(
      <ClipList
        items={items} images={{ "120": "thumb.png" }} activeIndex={activeIndex} query="" current
        onHover={noop} onPaste={noop} onCopy={noop} onPin={noop} onDelete={noop} onPreview={noop}
      />,
    );
    const html = render(items, 120);
    expect(html).toMatch(/<ul [^>]*id="clips"[^>]*role="listbox"/);
    const options = html.match(/<li [^>]*role="option"[^>]*>/g) ?? [];
    expect(options.length).toBeLessThan(50);
    const selected = options.find((option) => option.includes('aria-selected="true"'));
    expect(selected).toContain('id="clip-120"');
    expect(selected).toContain('aria-posinset="121"');
    expect(selected).toContain('aria-setsize="300"');
    expect(html).toContain('src="thumb.png"');
    expect(html).toContain("剪贴板内容与最新一条相同");
    expect(render(items.slice(0, 12), 0).match(/role="option"/g)).toHaveLength(12);
    expect(render([], 0)).toContain("还没有剪贴内容");
  });
}
