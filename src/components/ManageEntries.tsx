import { useState } from "react";
import type { LauncherEntry } from "../lib/types";
import { KIND_LABEL } from "../lib/types";
import { cx } from "../lib/dom";
import { BackButton } from "./BackButton";
import { GLYPHS } from "./KindGlyph";

interface Props {
  entries: LauncherEntry[];
  icons: Record<string, string | null>;
  configError: string | null;
  onAdd: () => void;
  onEdit: (entry: LauncherEntry) => void;
  onTogglePin: (entry: LauncherEntry) => Promise<void>;
  onDelete: (entry: LauncherEntry) => Promise<void>;
  onClose: () => void;
}

/** Entry list and its actions. Kept apart from Settings, which no longer scrolls
 * the whole list before reaching the switches. */
export function ManageEntries({
  entries,
  icons,
  configError,
  onAdd,
  onEdit,
  onTogglePin,
  onDelete,
  onClose,
}: Props) {
  const [pendingDelete, setPendingDelete] = useState<string | null>(null);
  const [message, setMessage] = useState<{ kind: "error" | "ok"; text: string } | null>(null);

  const remove = async (entry: LauncherEntry) => {
    setMessage(null);
    try {
      await onDelete(entry);
      setPendingDelete(null);
    } catch (e) {
      setMessage({ kind: "error", text: String(e) });
    }
  };

  return (
    <div
      className="settings"
      onKeyDown={(e) => {
        // Escape must still reach the app-level handler (hide the window).
        if (e.key !== "Escape") e.stopPropagation();
      }}
    >
      <header className="editor-head">
        <div className="head-title">
          <BackButton onBack={onClose} />
          <div>
            <h2>管理入口</h2>
            <p className="hint">程序、文件夹、文件与网址。快捷键、剪贴板等设置在“设置”里。</p>
          </div>
        </div>
        <button type="button" className="button primary small" onClick={onAdd}>
          添加入口
        </button>
      </header>

      <div className="panel-body">
        {configError && (
          <p className="error" role="alert">
            {configError}
          </p>
        )}
        {message && (
          <p className={cx("notice", message.kind === "error" ? "error" : "ok")} role="status">
            {message.text}
          </p>
        )}

        {entries.length === 0 ? (
          <p className="empty-inline">还没有入口，点击右上角“添加入口”开始。</p>
        ) : (
          <ul className="manage-list">
            {entries.map((entry) => {
              const icon = icons[entry.id];
              const confirming = pendingDelete === entry.id;
              return (
                <li key={entry.id} className="manage-item">
                  <span className="result-icon">
                    {icon ? <img src={icon} alt="" draggable={false} /> : GLYPHS[entry.kind]}
                  </span>
                  <span className="result-main">
                    <span className="result-name">
                      {entry.name}
                      {entry.pinned && <span className="badge">置顶</span>}
                    </span>
                    <span className="result-sub">
                      {KIND_LABEL[entry.kind]} · {entry.target}
                    </span>
                  </span>
                  {confirming ? (
                    <span className="confirm">
                      <span>确定删除？</span>
                      <button type="button" className="button danger small" onClick={() => void remove(entry)}>
                        删除
                      </button>
                      <button type="button" className="button ghost small" onClick={() => setPendingDelete(null)}>
                        取消
                      </button>
                    </span>
                  ) : (
                    <span className="manage-actions">
                      <button
                        type="button"
                        className="button ghost small"
                        onClick={() => onTogglePin(entry)}
                      >
                        {entry.pinned ? "取消置顶" : "置顶"}
                      </button>
                      <button type="button" className="button ghost small" onClick={() => onEdit(entry)}>
                        编辑
                      </button>
                      <button type="button" className="button ghost small" onClick={() => setPendingDelete(entry.id)}>
                        删除
                      </button>
                    </span>
                  )}
                </li>
              );
            })}
          </ul>
        )}
      </div>
    </div>
  );
}
