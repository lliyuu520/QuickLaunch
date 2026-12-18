import { useEffect, useRef, useState } from "react";
import { cx } from "../lib/dom";
import type { ClipItem, NoteColor } from "../lib/types";
import { clipPreview, relativeTime, sourceLabel } from "../lib/clips";
import { NOTE_COLOR_LABEL, noteLines } from "../lib/notes";
import { QrView } from "./QrView";

/**
 * Small floating layer over the launcher: the full text / full image of a
 * clipboard row and the note preview with clickable todos.
 */
export type OverlayState =
  | { kind: "clip"; item: ClipItem; image?: string }
  | { kind: "note"; title: string; content: string; color: NoteColor; id: string }
  | { kind: "qr"; text?: string; noteId?: string; label?: string };

interface Props {
  overlay: OverlayState;
  /** Ctrl+Enter: copy (or paste) the item and close the window. */
  onSubmit?: (copy: boolean) => void;
  onToggleTodo?: (line: number) => void;
  onClose: () => void;
  /** Copy the text with soft-wrapped lines joined (system clipboard). */
  onCopyClean: (item: ClipItem) => void;
  /** Opens the QR view for the clipboard text on screen. */
  onOpenQr?: (text: string) => void;
  /** Opens the QR view for the note on screen (snippets expand on the backend). */
  onOpenNoteQr?: (noteId: string) => void;
  /** Copies the QR view's source text to the clipboard (via the backend). */
  onCopyText?: (text: string) => void;
}

/** Enter with an app's own modifier: submit rather than fall through to the
 * list below, where Enter would launch whatever row is selected. */
const SUBMIT = (event: KeyboardEvent) => event.key === "Enter" && (event.ctrlKey || event.metaKey || event.shiftKey);

export function Overlay({
  overlay,
  onSubmit,
  onToggleTodo,
  onClose,
  onCopyClean,
  onOpenQr,
  onOpenNoteQr,
  onCopyText,
}: Props) {
  const [status, setStatus] = useState<{ text: string; error: boolean } | null>(null);
  const qrTextRef = useRef<string>("");

  useEffect(() => {
    setStatus(null);
  }, [overlay]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (overlay.kind === "qr") {
        // Focus stays in the search box below the overlay (see the mousedown
        // handler), so every key must be swallowed here or it would edit the
        // query underneath. Esc closes; Ctrl+S saves; Ctrl+Enter copies.
        event.stopPropagation();
        if (event.key === "Escape") {
          event.preventDefault();
          onClose();
          return;
        }
        event.preventDefault();
        if (event.ctrlKey && event.key.toLowerCase() === "s") {
          // QrView handles Ctrl+S itself; nothing to do here.
        } else if (SUBMIT(event) && onCopyText && qrTextRef.current) {
          event.stopImmediatePropagation();
          void onCopyText(qrTextRef.current);
          setStatus({ text: "已复制原文", error: false });
        }
        return;
      }
      if (event.key === "Escape") {
        event.stopPropagation();
        onClose();
      } else if (SUBMIT(event) && onSubmit) {
        event.preventDefault();
        onSubmit(event.shiftKey);
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [overlay, onClose, onSubmit, onCopyText]);

  if (overlay.kind === "qr") {
    return (
      <div
        className="overlay"
        role="dialog"
        aria-modal="true"
        onMouseDown={(event) => {
          event.preventDefault();
        }}
      >
        <section className="overlay-card qr-card">
          <header className="overlay-head">
            <span>{overlay.label ?? "二维码"}</span>
            {status && (
              <span className={cx("qr-status", status.error && "is-error")} role="status">
                {status.text}
              </span>
            )}
            <span className="spacer" />
            <button type="button" className="button ghost small" onClick={onClose} title="关闭 (Esc)">
              关闭
            </button>
          </header>
          <div className="overlay-body">
            <QrView
              text={overlay.text ?? ""}
              noteId={overlay.noteId}
              onCopyText={(value) => {
                onCopyText?.(value);
                setStatus({ text: "已复制原文", error: false });
              }}
              onEncoded={(value) => {
                qrTextRef.current = value;
              }}
              onStatus={(text, error) => setStatus({ text, error })}
            />
          </div>
        </section>
      </div>
    );
  }

  return (
    <div
      className="overlay"
      role="dialog"
      aria-modal="true"
      onMouseDown={(event) => {
        // Keep focus where it was; the overlay closes on its own controls.
        event.preventDefault();
      }}
    >
      <section className="overlay-card">
        {overlay.kind === "clip" ? (
          <>
            <header className="overlay-head">
              <span>
                {sourceLabel(overlay.item.source)} · {relativeTime(overlay.item.createdAt)}
                {overlay.item.kind === "image" && ` · ${overlay.item.width}×${overlay.item.height}`}
              </span>
              <button type="button" className="button ghost small" onClick={onClose} title="关闭 (Esc)">
                关闭
              </button>
            </header>
            <div className="overlay-body">
              {overlay.item.kind === "image" ? (
                overlay.image ? (
                  <img className="overlay-image" src={overlay.image} alt="" draggable={false} />
                ) : (
                  <p className="hint">图片正在加载…</p>
                )
              ) : (
                <pre className="overlay-text">{overlay.item.text ?? clipPreview(overlay.item)}</pre>
              )}
            </div>
            {overlay.item.kind === "text" && (
              <footer className="overlay-foot">
                <span className="hint">Ctrl+Enter 粘贴 · Shift+Enter 复制单行文本 · Esc 关闭</span>
                <span className="spacer" />
                <button
                  type="button"
                  className="button ghost small"
                  onClick={() => onCopyClean(overlay.item)}
                  title="合并换行后复制到系统剪贴板"
                >
                  复制单行
                </button>
                {onOpenQr && (
                  <button
                    type="button"
                    className="button ghost small"
                    onClick={() => onOpenQr(overlay.item.text ?? "")}
                    title="把这段文字生成二维码"
                  >
                    二维码
                  </button>
                )}
              </footer>
            )}
          </>
        ) : (
          <>
            <header className="overlay-head">
              <span className={cx("note-title", `is-${overlay.color}`)}>{overlay.title}</span>
              <button type="button" className="button ghost small" onClick={onClose} title="关闭 (Esc)">
                关闭
              </button>
            </header>
            <div className="overlay-body">
              <ul className="note-read">
                {noteLines(overlay.content).map((line) =>
                  line.checkbox ? (
                    <li key={line.index} className={cx("todo", line.checked && "is-done")}>
                      <label className="checkbox">
                        <input
                          type="checkbox"
                          checked={line.checked}
                          onChange={() => onToggleTodo?.(line.index)}
                        />
                        <span>{line.text.trim() || "（空待办）"}</span>
                      </label>
                    </li>
                  ) : (
                    <li key={line.index} className="note-read-line">
                      {line.text || "\u00a0"}
                    </li>
                  ),
                )}
              </ul>
            </div>
            <footer className="overlay-foot">
              <span className="hint">
                {NOTE_COLOR_LABEL[overlay.color]} · Ctrl+Enter 粘贴 · Esc 关闭
              </span>
              <span className="spacer" />
              {onOpenNoteQr && (
                <button
                  type="button"
                  className="button ghost small"
                  onClick={() => onOpenNoteQr(overlay.id)}
                  title="把这条便签生成二维码"
                >
                  二维码
                </button>
              )}
            </footer>
          </>
        )}
      </section>
    </div>
  );
}
