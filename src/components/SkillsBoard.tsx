import { useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import type { SkillItem, SkillsView } from "../lib/types";
import { cx } from "../lib/dom";
import { Highlight } from "./Highlight";

import { DEFAULT_SKILL_GROUP, hiddenPassiveCount, skillColumns } from "../lib/skills";

interface Props {
  view: SkillsView | null;
  loading: boolean;
  query: string;
  group: string | null;
  items: SkillItem[];
  activeIndex: number;
  showPassive: boolean;
  onTogglePassive: () => void;
  onGroup: (group: string | null) => void;
  onHover: (index: number) => void;
  /** Enter: copy `/name` (or paste when Ctrl+Enter). */
  onCopy: (skill: SkillItem) => void;
  onPaste: (skill: SkillItem) => void;
  onRefresh: () => void;
  /** Opens the hand-editable `skills-layout.json`. */
  onEditLayout: () => void;
}

const SHORT_TAB_LABELS: Record<string, string> = {
  top: "常用",
  dev: "研发",
  ops: "专项",
  growth: "求职",
  other: "其他",
};

function tabLabel(id: string, title: string): string {
  if (SHORT_TAB_LABELS[id]) return SHORT_TAB_LABELS[id];
  return title.replace(/^\d+\s*·\s*/, "").split(/[·与/]/)[0].trim() || title;
}

/** "Skills 速查": the installed agent skills as one compact card per column. */
export function SkillsBoard({
  view,
  loading,
  query,
  group,
  items,
  activeIndex,
  showPassive,
  onTogglePassive,
  onGroup,
  onHover,
  onCopy,
  onPaste,
  onRefresh,
  onEditLayout,
}: Props) {
  const boardRef = useRef<HTMLDivElement>(null);
  const [expanded, setExpanded] = useState(false);
  const searching = query.trim().length > 0;
  const passiveCount = useMemo(() => hiddenPassiveCount(view, group, query), [view, group, query]);
  const shown = useMemo(
    () => skillColumns(items, view?.categories ?? [], !searching && showPassive),
    [items, view, searching, showPassive],
  );
  const total = view?.skills.length ?? 0;

  const { activeCounts, allCounts, activeTotal } = useMemo(() => {
    const active = new Map<string, number>();
    const all = new Map<string, number>();
    let activeSum = 0;
    for (const skill of view?.skills ?? []) {
      all.set(skill.category, (all.get(skill.category) ?? 0) + 1);
      if (!skill.passive) {
        active.set(skill.category, (active.get(skill.category) ?? 0) + 1);
        activeSum += 1;
      }
    }
    return { activeCounts: active, allCounts: all, activeTotal: activeSum };
  }, [view]);

  useEffect(() => {
    const node = boardRef.current?.querySelector(`[data-skill-index="${activeIndex}"]`);
    node?.scrollIntoView({ block: "nearest" });
  }, [activeIndex, shown]);

  if (loading && !view) {
    return <div className="empty">正在读取技能…</div>;
  }

  const categories = (view?.categories ?? []).filter((category) => (allCounts.get(category.id) ?? 0) > 0);
  const showHotkeys = !searching && group === DEFAULT_SKILL_GROUP;

  return (
    <div className="skills-sheet">
      <nav className="skills-groups" aria-label="技能分类">
        {[
          ...categories.map((category) => ({
            id: category.id as string | null,
            label: tabLabel(category.id, category.title),
            count: (showPassive ? allCounts : activeCounts).get(category.id) ?? 0,
          })),
          { id: null, label: "全部", count: showPassive ? total : activeTotal },
        ].map((item) => {
          const isSelected = !searching && group === item.id;
          return (
            <button
              key={item.id === null ? "all" : `category:${item.id}`}
              type="button"
              className={cx("skill-group", isSelected && "is-on")}
              aria-pressed={isSelected}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => onGroup(item.id)}
            >
              {item.label}
              <span className="skill-group-count">{item.count}</span>
            </button>
          );
        })}
        <span className="spacer" />
        <button
          type="button"
          className="skill-group skill-tool"
          title="重新读取 SKILL.md 与 skills-layout.json"
          onMouseDown={(event) => event.preventDefault()}
          onClick={onRefresh}
        >
          刷新
        </button>
        <button
          type="button"
          className="skill-group skill-tool"
          title="打开 skills-layout.json（首次会创建模板），改完点刷新"
          onMouseDown={(event) => event.preventDefault()}
          onClick={onEditLayout}
        >
          布局
        </button>
        <button
          type="button"
          className={cx("skill-group skill-tool", expanded && "is-on")}
          aria-pressed={expanded}
          title="显示完整描述"
          onMouseDown={(event) => event.preventDefault()}
          onClick={() => setExpanded((value) => !value)}
        >
          {expanded ? "紧凑" : "详细"}
        </button>
      </nav>

      {shown.length === 0 ? (
        <div className="empty">
          <p className="empty-title">{searching ? `没有匹配「${query.trim()}」的技能` : "当前分组暂无主动技能"}</p>
          <p className="empty-hint">
            {searching
              ? "支持技能名、中文口令（如 盘一下 / 审一下 / 防呆）和拼音首字母搜索。"
              : passiveCount > 0
                ? `该分组有 ${passiveCount} 个被动/已合并技能已折叠，搜索框打字可直接命中。`
                : "会读取 ~/.agents/skills、~/.dsh/skills、~/.zcode/skills 与插件的 skills 目录里的 SKILL.md；可 / 唤起的命令来自 ~/.zcode/commands。"}
          </p>
          {!searching && passiveCount > 0 && (
            <button type="button" className="button ghost small" onClick={onTogglePassive}>
              展开 {passiveCount} 个被动技能
            </button>
          )}
          {view?.layoutPath && !searching && passiveCount === 0 && (
            <p className="hint path-hint">分类文件：{view.layoutPath}</p>
          )}
        </div>
      ) : (
        <div className={cx("skills-board", expanded && "is-detailed")} ref={boardRef} id="skills-board" role="listbox" aria-label="技能">
          {shown.map(({ category, skills }) => (
            <section
              key={category.id}
              className="skill-column"
              data-skill-category={category.id}
              style={{ "--skill-custom-accent": category.color || undefined, "--skill-custom-tint": category.background || undefined } as CSSProperties}
            >
              <header className="skill-column-head">
                <span className="skill-column-title">{category.title}</span>
                <span className="skill-column-count">{skills.length}</span>
              </header>
              <ul className="skill-column-list">
                {skills.map(({ skill, index }) => (
                  <li
                    key={`${skill.path}:${index}`}
                    id={`skill-card-${index}`}
                    data-skill-index={index}
                    role="option"
                    aria-selected={index === activeIndex}
                    className={cx("skill-card", index === activeIndex && "is-active", skill.passive && "is-passive")}
                    onMouseMove={() => {
                      if (index !== activeIndex) onHover(index);
                    }}
                    onMouseDown={(event) => event.preventDefault()}
                    onClick={() => onCopy(skill)}
                    onDoubleClick={() => onPaste(skill)}
                    title={
                      skill.passive
                        ? `被动技能：单击复制口令${skill.detail ? `\n${skill.detail}` : ""}`
                        : skill.slash
                          ? `单击复制 /${skill.slash}，双击粘贴${skill.detail ? `\n${skill.detail}` : ""}`
                          : `口令唤起：单击复制口令，双击粘贴${skill.detail ? `\n${skill.detail}` : ""}`
                    }
                  >
                    {showHotkeys && index < 9 && (
                      <span className="skill-hotkey" aria-hidden="true">
                        {index + 1}
                      </span>
                    )}
                    <span className="skill-card-text">
                      <span className="skill-name">
                        <Highlight text={skill.name} query={query} />
                      </span>
                      <span className="skill-desc">
                        <Highlight text={expanded ? skill.detail || skill.description : skill.short} query={query} />
                      </span>
                    </span>
                    {skill.slash && <span className="skill-tag">/{skill.slash}</span>}
                    {!skill.slash && skill.tag && <span className="skill-tag">{skill.tag}</span>}
                  </li>
                ))}
              </ul>
            </section>
          ))}
          {!searching && passiveCount > 0 && (
            <div className="skill-passive-bar">
              <span>
                {showPassive
                  ? `已展开 ${passiveCount} 个被动自动触发 / 已合并技能`
                  : `已隐藏 ${passiveCount} 个被动自动触发 / 已合并技能（搜字可直接命中）`}
              </span>
              <button
                type="button"
                className="skill-group"
                onMouseDown={(event) => event.preventDefault()}
                onClick={onTogglePassive}
              >
                {showPassive ? "收起" : "展开"}
              </button>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
