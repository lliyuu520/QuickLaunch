import { useEffect, useRef } from "react";
import type { NoteItem } from "../lib/types";
import { cx } from "../lib/dom";
import { NOTE_COLOR_LABEL, noteAge, notePreview, noteTitle, openTodos } from "../lib/notes";
import { Highlight } from "./Highlight";
import { QR_GLYPH } from "./ClipList";

interface Props {
  notes: NoteItem[];
  activeIndex: number;
  query: string;
  onHover: (index: number) => void;
  onOpen: (note: NoteItem) => void;
  onEdit: (note: NoteItem) => void;
  onPaste: (note: NoteItem) => void;
  onPin: (note: NoteItem) => void;
  onDelete: (note: NoteItem) => void;
  onNew: () => void;
  /** "生成二维码" for this note. */
  onQr?: (note: NoteItem) => void;
}

/** Notes list: pinned first, newest edit first, keyboard-driven. */
export function NoteList({
  notes,
  activeIndex,
  query,
  onHover,
  onOpen,
  onEdit,
  onPaste,
  onPin,
  onDelete,
  onNew,
  onQr,
}: Props) {
  const listRef = useRef<HTMLUListElement>(null);

  useEffect(() => {
    const node = listRef.current?.children[activeIndex] as HTMLElement | undefined;
    node?.scrollIntoView({ block: "nearest" });
  }, [activeIndex, notes.length]);

  if (notes.length === 0) {
    return (
      <div className="empty">
        <p className="empty-title">
          {query.trim() ? `没有匹配「${query.trim()}」的便签` : "还没有便签"}
        </p>
        <p className="empty-hint">便签会自动保存；也可以在启动页输入 n 加空格快速记下。</p>
        <button type="button" className="button primary" onClick={onNew}>
          新建便签
        </button>
      </div>
    );
  }

  return (
    <>
      <div className="note-list-head">
        <span className="note-list-count">{notes.length} 条便签</span>
        <button type="button" className="button primary small" onMouseDown={(event) => event.preventDefault()} onClick={onNew}>
          新建便签
        </button>
      </div>
      <ul className="clip-list note-list" ref={listRef} role="listbox" aria-label="便签">
      {notes.map((note, index) => {
        const active = index === activeIndex;
        const todos = openTodos(note);
        const preview = notePreview(note);
        return (
          <li
            key={note.id}
            id={`note-${note.id}`}
            role="option"
            aria-selected={active}
            className={cx(
              "clip",
              "note",
              `is-${note.color}`,
              active && "is-active",
              note.pinned && "is-pinned",
            )}
            onMouseMove={() => {
              if (index !== activeIndex) onHover(index);
            }}
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => onOpen(note)}
            onDoubleClick={() => onPaste(note)}
          >
            <span className="note-body">
              <span className="note-title">
                <Highlight text={noteTitle(note)} query={query} />
              </span>
              <span className="note-preview">
                {preview ? <Highlight text={preview} query={query} /> : "（空白便签）"}
              </span>
              <span className="clip-meta">
                {noteAge(note)}
                {todos > 0 && (
                  <>
                    <span aria-hidden="true">·</span>
                    <span>{todos} 项待办</span>
                  </>
                )}
                {note.color !== "default" && (
                  <>
                    <span aria-hidden="true">·</span>
                    <span>{NOTE_COLOR_LABEL[note.color]}</span>
                  </>
                )}
                {note.tags.map((tag) => (
                  <span key={tag} className="tag">
                    #{tag}
                  </span>
                ))}
              </span>
            </span>
            <span className="clip-actions is-visible">
              <button
                type="button"
                className="button ghost small"
                tabIndex={-1}
                onClick={(event) => {
                  event.stopPropagation();
                  onPaste(note);
                }}
              >
                粘贴
              </button>
              <button
                type="button"
                className="button ghost small"
                tabIndex={-1}
                onClick={(event) => {
                  event.stopPropagation();
                  onEdit(note);
                }}
              >
                编辑
              </button>
              {onQr && (
                <button
                  type="button"
                  className="button ghost small icon-only"
                  tabIndex={-1}
                  title="生成二维码"
                  aria-label="生成二维码"
                  onClick={(event) => {
                    event.stopPropagation();
                    onQr(note);
                  }}
                >
                  {QR_GLYPH}
                </button>
              )}
              <button
                type="button"
                className="button ghost small"
                tabIndex={-1}
                aria-pressed={note.pinned}
                title={note.pinned ? "取消置顶" : "置顶"}
                onClick={(event) => {
                  event.stopPropagation();
                  onPin(note);
                }}
              >
                置顶
              </button>
              <button
                type="button"
                className="button ghost small danger-text"
                tabIndex={-1}
                title="删除"
                onClick={(event) => {
                  event.stopPropagation();
                  onDelete(note);
                }}
              >
                删除
              </button>
            </span>
          </li>
        );
      })}
      </ul>
    </>
  );
}
