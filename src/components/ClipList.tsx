import { useEffect, useRef, type ReactElement } from "react";
import type { ClipItem } from "../lib/types";
import { cx } from "../lib/dom";
import { clipColor, clipPreview, clipSubtitle, relativeTime, sourceLabel } from "../lib/clips";
import { Highlight } from "./Highlight";

/** Text longer than this collapses in the list and expands on demand. */
const LONG_TEXT = 220;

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

interface Props {
  items: ClipItem[];
  images: Record<string, string>;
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
  /** Opens the full text / full-size image preview. */
  onPreview: (item: ClipItem) => void;
}

/** Clipboard history list: one row per copy, keyboard-driven like the results. */
export function ClipList({
  items,
  images,
  activeIndex,
  query,
  current,
  onHover,
  onPaste,
  onCopy,
  onPin,
  onDelete,
  onSaveNote,
  onPreview,
}: Props) {
  const listRef = useRef<HTMLUListElement>(null);

  useEffect(() => {
    const node = listRef.current?.children[activeIndex] as HTMLElement | undefined;
    node?.scrollIntoView({ block: "nearest" });
  }, [activeIndex, items.length]);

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
    <ul className="clip-list" ref={listRef} role="listbox" aria-label="剪贴板历史">
      {items.map((item, index) => {
        const active = index === activeIndex;
        const preview = clipPreview(item);
        const subtitle = clipSubtitle(item);
        const long = item.kind === "text" && (item.text ?? "").length > LONG_TEXT;
        const swatch = item.kind === "text" && !item.files ? clipColor(item) : null;
        return (
          <li
            key={item.id}
            id={`clip-${item.id}`}
            role="option"
            aria-selected={active}
            className={cx("clip", active && "is-active", item.pinned && "is-pinned", item.files && "is-files")}
            onMouseMove={() => {
              if (index !== activeIndex) onHover(index);
            }}
            onMouseDown={(event) => event.preventDefault()}
            onDoubleClick={() => onPaste(item)}
          >
            <span className="clip-icon" aria-hidden="true">
              {item.files?.length ? (
                <svg {...COMMON}>
                  <path d="M3.5 7.5h6l1.8 2h9.2v9H3.5z" />
                </svg>
              ) : item.kind === "image" && images[item.id] ? (
                <img
                  src={images[item.id]}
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
                <span
                  className="clip-swatch"
                  style={{ background: swatch }}
                  title={swatch}
                  aria-label={`颜色 ${swatch}`}
                />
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
                <span>{sourceLabel(item.source)}</span>
                <span aria-hidden="true">·</span>
                <span>{relativeTime(item.createdAt)}</span>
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
      })}
      <li className="clip-list-tail" aria-hidden="true">
        {current ? "剪贴板内容与最新一条相同" : "复制内容会自动出现在这里"}
      </li>
    </ul>
  );
}
