import type { LauncherEntry } from "../lib/types";
import type { ListRow } from "../lib/commands";
import type { FileState } from "../lib/fileSearch";
import { cx } from "../lib/dom";
import { FILE_SEARCH_NOTICE } from "../lib/launcherSearch";
import { QuickDock } from "./QuickDock";
import { ResultList } from "./ResultList";

interface Props {
  entries: LauncherEntry[];
  /** Pinned entries in the two-row dock (most used first). */
  docked: LauncherEntry[];
  icons: Record<string, string | null>;
  fileState: FileState | null;
  configError: string | null;
  editable: boolean;
  query: string;
  rows: ListRow[];
  /** The text rows are matched against (prefix stripped). */
  searchText: string;
  activeIndex: number;
  fileActionsBlocked: boolean;
  onLaunchEntry: (entry: LauncherEntry) => void;
  onUnpinEntry: (entry: LauncherEntry) => void;
  onManage: () => void;
  onAdd: () => void;
  onHoverRow: (index: number) => void;
  onActivateRow: (row: ListRow) => void;
  onTogglePinEntry: (entry: LauncherEntry) => void;
}

/** The launch view: pinned dock plus the result list / empty states. */
export function SearchBody({
  entries,
  docked,
  icons,
  fileState,
  configError,
  editable,
  query,
  rows,
  searchText,
  activeIndex,
  fileActionsBlocked,
  onLaunchEntry,
  onUnpinEntry,
  onManage,
  onAdd,
  onHoverRow,
  onActivateRow,
  onTogglePinEntry,
}: Props) {
  return (
    <>
      {/* Two fixed rows of pinned programs above the launch list; a
          broken or empty config keeps the plain list instead. */}
      {entries.length > 0 && (
        <QuickDock
          entries={docked}
          icons={icons}
          onLaunch={onLaunchEntry}
          onUnpin={onUnpinEntry}
          onAdd={onManage}
        />
      )}
      <main className="body" id="results">
        {fileState && (
          <p className={cx("notice banner", fileState.status === "failed" && "error")} role="status">
            {fileState.status === "success"
              ? `找到 ${fileState.hits.length} 个文件`
              : FILE_SEARCH_NOTICE[fileState.status]}
          </p>
        )}
        {configError && !editable ? (
          <div className="empty">
            <p className="empty-title">配置文件损坏</p>
            <p className="empty-hint">
              原文件已保留在 {configError.match(/[A-Z]:\\[^，]+/)?.[0] ?? "配置目录"}。
              修复后重新呼出即可加载；如需放弃原内容，请点击上方“备份后重新开始”。
            </p>
          </div>
        ) : entries.length === 0 && !query.trim() ? (
          <EmptyFirst onAdd={onAdd} />
        ) : !query.trim() && !rows.length && docked.length ? (
          <p className="empty-hint">所有入口都在上方常用区。按 Alt+1 至 Alt+9 启动前九格，Alt+0 启动第十格。</p>
        ) : fileActionsBlocked ? null : rows.length === 0 ? (
          <div className="empty">
            <p className="empty-title">{`没有匹配「${query.trim()}」的入口`}</p>
            <p className="empty-hint">
              试试名称、拼音或文件名；也可以用 n 记便签、c 搜剪贴板、s 搜技能。
            </p>
            <button type="button" className="button primary" onClick={onAdd}>
              添加入口
            </button>
          </div>
        ) : (
          <ResultList
            rows={rows}
            icons={icons}
            query={searchText}
            activeIndex={activeIndex}
            onHover={onHoverRow}
            onActivate={onActivateRow}
            onTogglePin={onTogglePinEntry}
          />
        )}
      </main>
    </>
  );
}

function EmptyFirst({ onAdd }: { onAdd: () => void }) {
  return (
    <div className="empty">
      <p className="empty-title">正在带入系统里的程序</p>
      <p className="empty-hint">
        开始菜单、桌面、App Paths 和 Microsoft Store 应用会在后台自动加入，
        通常几秒内完成；也可以直接手动添加。
      </p>
      <button type="button" className="button primary" onClick={onAdd}>
        手动添加
      </button>
    </div>
  );
}
