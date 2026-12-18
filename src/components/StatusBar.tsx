import { DEFAULT_SKILL_GROUP } from "../lib/skills";

interface Props {
  skillMode: boolean;
  skillsOpen: boolean;
  totalSkills: number;
  visibleSkills: number;
  currentSkillGroup: string | null;
  notesOpen: boolean;
  noteMode: boolean;
  noteCount: number;
  historyOpen: boolean;
  pasteOnEnter: boolean;
  clipCount: number;
  clipLimit: number;
  fileActionsBlocked: boolean;
  query: string;
  entryCount: number;
  hotkey: string;
  onOpenShortcuts: () => void;
}

/** Bottom status bar: key hints and counts for whichever view is showing. */
export function StatusBar({
  skillMode,
  skillsOpen,
  totalSkills,
  visibleSkills,
  currentSkillGroup,
  notesOpen,
  noteMode,
  noteCount,
  historyOpen,
  pasteOnEnter,
  clipCount,
  clipLimit,
  fileActionsBlocked,
  query,
  entryCount,
  hotkey,
  onOpenShortcuts,
}: Props) {
  return (
    <footer className="statusbar">
      {skillMode && !skillsOpen ? (
        <>
          <span><kbd>Enter</kbd> 打开技能页并定位</span>
          <span className="spacer" />
          <span className="count">{totalSkills} 个技能</span>
        </>
      ) : skillsOpen ? (
        <>
          <span>
            <kbd>↑</kbd>
            <kbd>↓</kbd> 选择
          </span>
          <span>
            <kbd>Enter</kbd> 复制 /name
          </span>
          <span>
            <kbd>Ctrl</kbd>+<kbd>Enter</kbd> 粘贴
          </span>
          {!query.trim() && currentSkillGroup === DEFAULT_SKILL_GROUP && visibleSkills > 0 && (
            <span>
              <kbd>Alt</kbd>+<kbd>1…{Math.min(9, visibleSkills)}</kbd> 直贴
            </span>
          )}
          <span className="spacer" />
          <span className="count">
            {query.trim()
              ? `${visibleSkills} / ${totalSkills} 个技能`
              : `${visibleSkills} 显示 · 共 ${totalSkills} 个`}
          </span>
        </>
      ) : notesOpen || noteMode ? (
        <>
          <span className="hint-inline">点行内的按钮：编辑 · 置顶 · 删除 · 粘贴</span>
          <span className="spacer" />
          <span className="count">{noteCount} 条便签</span>
        </>
      ) : historyOpen ? (
        <>
          <span>
            <kbd>↑</kbd>
            <kbd>↓</kbd> 选择
          </span>
          <span>
            <kbd>Enter</kbd> {pasteOnEnter ? "粘贴" : "复制"}
          </span>
          <span>
            <kbd>Ctrl</kbd>+<kbd>Enter</kbd> 粘贴
          </span>
          <span>
            <kbd>Ctrl</kbd>+<kbd>P</kbd> 固定
          </span>
          <span>
            <kbd>Del</kbd> 删除
          </span>
          <span>
            <kbd>Ctrl</kbd>+<kbd>1</kbd>…<kbd>4</kbd> 筛选
          </span>
          <span className="spacer" />
          <span className="count" title={`最多保存 ${clipLimit} 条`}>
            {clipCount} / {clipLimit} 条
          </span>
        </>
      ) : (
        <>
          <span>
            <kbd>↑</kbd>
            <kbd>↓</kbd> 选择
          </span>
          {!fileActionsBlocked && (
            <span><kbd>Enter</kbd> 打开</span>
          )}
          <span>
            <kbd>Tab</kbd> 切换视图
          </span>
          <span className="spacer" />
          <span className="count" title={`便签 ${noteCount} 条，剪贴板 ${clipCount} 条`}>
            {noteCount} 便签 · {clipCount} 剪贴
          </span>
          <button
            type="button"
            className="count count-button"
            title="打开快捷键设置"
            onMouseDown={(e) => e.preventDefault()}
            onClick={onOpenShortcuts}
          >
            {hotkey} 呼出 · {entryCount} 个入口
          </button>
        </>
      )}
    </footer>
  );
}
