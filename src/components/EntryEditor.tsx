import { useEffect, useRef, useState } from "react";
import type { EntryKind, LauncherEntry } from "../lib/types";
import { KIND_LABEL } from "../lib/types";
import { api } from "../lib/api";
import { cx } from "../lib/dom";
import { BackButton } from "./BackButton";
import { newId } from "../lib/dom";

interface Props {
  /** `null` creates a new entry. */
  initial: LauncherEntry | null;
  /** Pre-fills kind/target when adding from an empty state. */
  defaults?: { kind: EntryKind; target: string };
  onSave: (entry: LauncherEntry) => Promise<void>;
  onCancel: () => void;
}

const KINDS: EntryKind[] = ["program", "folder", "file", "url"];

const TARGET_HINT: Record<EntryKind, string> = {
  program: "可执行文件或 .lnk 快捷方式的完整路径",
  folder: "文件夹的完整路径",
  file: "文件的完整路径",
  url: "http:// 或 https:// 开头的网址",
};

const PICK_LABEL: Record<EntryKind, string | null> = {
  program: "选择程序…",
  folder: "选择文件夹…",
  file: "选择文件…",
  url: null,
};

function emptyEntry(kind: EntryKind, target: string): LauncherEntry {
  return {
    id: newId(),
    kind,
    name: "",
    target,
    keywords: [],
    arguments: undefined,
    workingDirectory: undefined,
    pinned: false,
    useCount: 0,
    lastUsedAt: undefined,
  };
}

function nameFromPath(path: string): string {
  const base = path.split(/[\\/]/).filter(Boolean).pop() ?? path;
  return base.replace(/\.(exe|lnk|url)$/i, "");
}

export function EntryEditor({ initial, defaults, onSave, onCancel }: Props) {
  const isNew = initial === null;
  const [draft, setDraft] = useState<LauncherEntry>(
    () => initial ?? emptyEntry(defaults?.kind ?? "program", defaults?.target ?? ""),
  );
  const [keywordsText, setKeywordsText] = useState(() => (initial?.keywords ?? []).join(" "));
  const [argsText, setArgsText] = useState(() => (initial?.arguments ?? []).join("\n"));
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const nameRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (isNew) nameRef.current?.focus();
  }, [isNew]);

  const patch = (changes: Partial<LauncherEntry>) => setDraft((d) => ({ ...d, ...changes }));

  const pick = async () => {
    const kind = draft.kind === "folder" ? "folder" : "file";
    try {
      const picked = await api.pickPath(kind);
      if (!picked) return;
      const name = draft.name.trim() || nameFromPath(picked.path);
      const nextKind: EntryKind =
        draft.kind === "program" && picked.isDir ? "folder" : draft.kind;
      patch({ target: picked.path, name, kind: nextKind });
    } catch (e) {
      setError(String(e));
    }
  };

  const submit = async (event: React.FormEvent) => {
    event.preventDefault();
    if (saving) return;
    const name = draft.name.trim();
    const target = draft.target.trim();
    if (!name) return setError("请填写名称");
    if (!target) return setError("请填写目标");
    if (draft.kind === "url" && !/^https?:\/\/\S+$/i.test(target)) {
      return setError("网址只支持 http:// 或 https:// 开头");
    }
    const keywords = keywordsText
      .split(/[\s,，]+/)
      .map((k) => k.trim())
      .filter(Boolean);
    const args = argsText
      .split("\n")
      .map((a) => a.trim())
      .filter(Boolean);
    const isExe = draft.kind === "program" && !/\.lnk$/i.test(target);

    const entry: LauncherEntry = {
      ...draft,
      name,
      target,
      keywords,
      arguments: isExe && args.length > 0 ? args : undefined,
      workingDirectory:
        isExe && draft.workingDirectory?.trim() ? draft.workingDirectory.trim() : undefined,
    };
    setSaving(true);
    setError(null);
    try {
      await onSave(entry);
    } catch (e) {
      setError(String(e));
      setSaving(false);
    }
  };

  const showArgs = draft.kind === "program" && !/\.lnk$/i.test(draft.target);
  const pickLabel = PICK_LABEL[draft.kind];

  return (
    <form
      className="editor"
      onSubmit={submit}
      // Escape must still reach the app-level handler (hide the window).
      onKeyDown={(e) => {
        if (e.key !== "Escape") e.stopPropagation();
      }}
    >
      <header className="editor-head">
        <div className="head-title">
          <BackButton onBack={onCancel} label="取消编辑" />
          <div>
            <h2>{isNew ? "添加入口" : "编辑入口"}</h2>
            <p className="hint">名称为必填项，关键词用于搜索，空格或逗号分隔。</p>
          </div>
        </div>
      </header>

      <div className="panel-body">
      <div className="field">
        <span className="label">类型</span>
        <div className="segmented" role="radiogroup" aria-label="类型">
          {KINDS.map((kind) => (
            <button
              key={kind}
              type="button"
              role="radio"
              aria-checked={draft.kind === kind}
              className={cx("segment", draft.kind === kind && "is-on")}
              onClick={() => patch({ kind })}
            >
              {KIND_LABEL[kind]}
            </button>
          ))}
        </div>
      </div>

      <label className="field">
        <span className="label">名称</span>
        <input
          ref={nameRef}
          value={draft.name}
          maxLength={80}
          placeholder="例如：VS Code"
          onChange={(e) => patch({ name: e.target.value })}
        />
      </label>

      <label className="field">
        <span className="label">目标</span>
        <div className="row">
          <input
            value={draft.target}
            spellCheck={false}
            placeholder={TARGET_HINT[draft.kind]}
            onChange={(e) => patch({ target: e.target.value })}
          />
          {pickLabel && (
            <button type="button" className="button" onClick={pick}>
              {pickLabel}
            </button>
          )}
        </div>
      </label>

      <label className="field">
        <span className="label">关键词</span>
        <input
          value={keywordsText}
          spellCheck={false}
          placeholder="例如：vscode vsc 编辑器"
          onChange={(e) => setKeywordsText(e.target.value)}
        />
      </label>

      {showArgs && (
        <>
          <label className="field">
            <span className="label">启动参数</span>
            <textarea
              value={argsText}
              rows={2}
              spellCheck={false}
              placeholder={"每行一个参数，例如：\n--new-window"}
              onChange={(e) => setArgsText(e.target.value)}
            />
          </label>
          <label className="field">
            <span className="label">工作目录</span>
            <div className="row">
              <input
                value={draft.workingDirectory ?? ""}
                spellCheck={false}
                placeholder="默认与程序同目录"
                onChange={(e) => patch({ workingDirectory: e.target.value })}
              />
              <button
                type="button"
                className="button"
                onClick={async () => {
                  const picked = await api.pickPath("folder");
                  if (picked) patch({ workingDirectory: picked.path });
                }}
              >
                选择…
              </button>
            </div>
          </label>
        </>
      )}

      <label className="field checkbox">
        <input
          type="checkbox"
          checked={draft.pinned}
          onChange={(e) => patch({ pinned: e.target.checked })}
        />
        <span>置顶显示</span>
      </label>

      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      </div>

      <footer className="editor-foot">
        <button type="button" className="button ghost" onClick={onCancel}>
          取消
        </button>
        <button type="submit" className="button primary" disabled={saving}>
          {saving ? "保存中…" : "保存"}
        </button>
      </footer>
    </form>
  );
}
