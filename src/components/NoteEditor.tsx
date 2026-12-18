import { useEffect, useRef, useState } from "react";
import type { NoteColor, NoteDraft, NoteItem } from "../lib/types";
import { cx, isComposing } from "../lib/dom";
import { errorText } from "../lib/errors";
import { NOTE_COLORS, NOTE_COLOR_LABEL, hasSnippets, noteLines } from "../lib/notes";
import { BackButton } from "./BackButton";

interface Props {
  note: NoteItem | null;
  onSave: (draft: NoteDraft) => Promise<void>;
  onCancel: () => void;
  /** Copies the note with snippets expanded, without closing the window. */
  onCopy: (id: string) => Promise<void>;
  /** Pastes the note into the window the user came from (closes the launcher). */
  onPaste: (id: string) => Promise<void>;
  onDelete?: (note: NoteItem) => Promise<void>;
  onToggleTodo: (note: NoteItem, line: number) => Promise<NoteItem>;
}

/** Full-screen note editor: auto-save is the caller's job (debounced), this
 * only reports the draft. */
export function NoteEditor({ note, onSave, onCancel, onCopy, onPaste, onDelete, onToggleTodo }: Props) {
  const [title, setTitle] = useState(note?.title ?? "");
  const [content, setContent] = useState(note?.content ?? "");
  const [tags, setTags] = useState((note?.tags ?? []).join(" "));
  const [color, setColor] = useState<NoteColor>(note?.color ?? "default");
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const [saved, setSaved] = useState(false);
  const bodyRef = useRef<HTMLTextAreaElement>(null);
  const first = useRef(true);
  // The last content this component read back from a todo toggle. The
  // auto-save effect skips exactly that echo, so ticking a box does not write
  // the same note again.
  const todoEcho = useRef<string | null>(null);
  // Set by anything the user edited; a todo echo never counts as user typing.
  const fieldDirty = useRef(false);
  const editVersion = useRef(0);
  const saveTimer = useRef<number | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);

  const markDirty = () => {
    fieldDirty.current = true;
    editVersion.current += 1;
  };

  const buildDraft = (): NoteDraft => ({
    id: note?.id,
    title,
    content,
    tags: tags.split(/\s+/).filter(Boolean),
    color,
  });

  useEffect(() => {
    requestAnimationFrame(() => {
      const target = bodyRef.current;
      if (!target) return;
      target.focus();
      target.setSelectionRange(target.value.length, target.value.length);
    });
  }, []);

  // Debounced auto-save: notes are cheap to write and losing a capture is not.
  useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    const echo = todoEcho.current;
    todoEcho.current = null;
    const draft: NoteDraft = {
      id: note?.id,
      title,
      content,
      tags: tags.split(/\s+/).filter(Boolean),
      color,
    };
    if (!content.trim() && !title.trim()) {
      setSaved(false);
      return;
    }
    const version = editVersion.current;
    const timer = window.setTimeout(() => {
      saveTimer.current = null;
      // A todo click lands on the same note with the same title and tags; its
      // effect already wrote everything, so only real edits save here.
      if (echo !== null && echo === content && !fieldDirty.current) {
        setSaved(true);
        return;
      }
      onSave(draft)
        .then(() => {
          if (editVersion.current === version) {
            fieldDirty.current = false;
          }
          setSaved(true);
          setMessage(null);
        })
        .catch((error) => {
          setSaved(false);
          setMessage({ kind: "error", text: errorText(error) });
        });
    }, 500);
    saveTimer.current = timer;
    return () => {
      window.clearTimeout(timer);
      if (saveTimer.current === timer) saveTimer.current = null;
    };
  }, [title, content, tags, color, note?.id, onSave]);

  const id = note?.id;
  const preview = noteLines(content).filter((line) => line.checkbox);

  const run = (action: () => Promise<void>) => {
    setMessage(null);
    action().catch((error) => setMessage({ kind: "error", text: errorText(error) }));
  };

  /** Todo clicks flush any pending edits first so toggling within the 500ms
   * debounce window never reverts newly typed text, then show the saved line
   * at once without triggering a duplicate auto-save. */
  const toggleTodo = async (line: number) => {
    if (!note) return;
    setMessage(null);
    const version = editVersion.current;
    try {
      if (fieldDirty.current) {
        if (saveTimer.current !== null) {
          window.clearTimeout(saveTimer.current);
          saveTimer.current = null;
        }
        await onSave(buildDraft());
        if (editVersion.current === version) {
          fieldDirty.current = false;
        }
      }
      const updated = await onToggleTodo(note, line);
      if (editVersion.current !== version) return;
      if (updated.content === content) {
        setSaved(true);
        return;
      }
      todoEcho.current = updated.content;
      setContent(updated.content);
      setSaved(true);
    } catch (error) {
      setMessage({ kind: "error", text: errorText(error) });
    }
  };

  return (
    <div className="settings note-editor" onKeyDown={(event) => {
      event.stopPropagation();
      if (event.key !== "Escape" || isComposing(event)) return;
      event.preventDefault();
      if (confirmDelete) setConfirmDelete(false);
      // Keep the editor mounted until the pending auto-save has finished.
      else if (!fieldDirty.current) onCancel();
    }}>
      <header className="editor-head">
        <div className="head-title">
          <BackButton onBack={onCancel} />
          <div>
            <h2>{note ? "编辑便签" : "新建便签"}</h2>
            <p className="hint">
              {saved ? "已自动保存" : "自动保存"} · 支持 <kbd>- [ ]</kbd> 待办与{" "}
              <kbd>{"{date}"}</kbd> <kbd>{"{time}"}</kbd> <kbd>{"{clipboard}"}</kbd> 片段
            </p>
          </div>
        </div>
      </header>

      {message && (
        <p className={cx("notice", message.kind === "error" ? "error" : "ok")} role="status">
          {message.text}
        </p>
      )}

      <div className="panel-body note-form">
        <label className="field">
          <span className="label">标题（可留空，取正文第一行）</span>
          <input
            value={title}
            placeholder="例如：周会要点"
            spellCheck={false}
            onChange={(e) => {
              markDirty();
              setTitle(e.target.value);
            }}
          />
        </label>

        <label className="field">
          <span className="label">正文</span>
          <textarea
            ref={bodyRef}
            className="note-text"
            value={content}
            spellCheck={false}
            placeholder={"- [ ] 写周报\n- [x] 发会议纪要\n今天的 {date} 待办"}
            onChange={(e) => {
              markDirty();
              setContent(e.target.value);
            }}
          />
        </label>

        <div className="row">
          <label className="field grow">
            <span className="label">标签（空格分隔）</span>
            <input
              value={tags}
              placeholder="工作 会议"
              spellCheck={false}
              onChange={(e) => {
                markDirty();
                setTags(e.target.value);
              }}
            />
          </label>
          <div className="field color-field">
            <span className="label">颜色</span>
            <span className="color-picker">
              {NOTE_COLORS.map((option) => (
                <button
                  key={option}
                  type="button"
                  className={cx("swatch", `is-${option}`, color === option && "is-on")}
                  title={NOTE_COLOR_LABEL[option]}
                  aria-label={NOTE_COLOR_LABEL[option]}
                  aria-pressed={color === option}
                  onClick={() => {
                    markDirty();
                    setColor(option);
                  }}
                />
              ))}
            </span>
          </div>
        </div>

        {preview.length > 0 && id && (
          <section className="settings-section">
            <span className="label">待办（点击勾选）</span>
            <ul className="todo-list">
              {preview.map((line) => (
                <li key={line.index} className={cx("todo", line.checked && "is-done")}>
                  <label className="checkbox">
                    <input
                      type="checkbox"
                      checked={line.checked}
                      onChange={() => void toggleTodo(line.index)}
                    />
                    <span>{line.text.trim() || "（空待办）"}</span>
                  </label>
                </li>
              ))}
            </ul>
          </section>
        )}

        {hasSnippets(content) && (
          <p className="hint">
            「复制」与「粘贴」时会把 {"{date}/{time}/{clipboard}"} 展开成当前值；这里保存的是原始模板。
          </p>
        )}
      </div>

      <footer className="editor-foot">
        {note &&
          (confirmDelete ? (
            <span className="confirm">
              <span>确定删除？</span>
              <button
                type="button"
                className="button danger small"
                onClick={() => run(async () => { await onDelete?.(note); onCancel(); })}
              >
                删除
              </button>
              <button type="button" className="button ghost small" onClick={() => setConfirmDelete(false)}>
                取消
              </button>
            </span>
          ) : (
            <button
              type="button"
              className="button ghost small danger-text"
              onClick={() => setConfirmDelete(true)}
            >
              删除
            </button>
          ))}
        <span className="spacer" />
        {note && (
          <>
            <button type="button" className="button ghost" onClick={() => run(() => onCopy(note.id))}>
              复制
            </button>
            <button type="button" className="button" onClick={() => run(() => onPaste(note.id))}>
              粘贴到原窗口
            </button>
          </>
        )}
        <button type="button" className="button primary" onClick={onCancel}>
          完成
        </button>
      </footer>
    </div>
  );
}
