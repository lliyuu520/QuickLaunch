import { useEffect, useMemo, useRef, useState } from "react";
import type { SkillItem, SkillsView } from "../lib/types";
import { cx } from "../lib/dom";
import { Highlight } from "./Highlight";

/** Groups the sheet by first letter, in a fixed order; "其他" catches the
 * rest (Chinese names, digits). */
const GROUPS: { id: string; label: string; test: (letter: string) => boolean }[] = [
  { id: "a", label: "A–F", test: (letter) => letter >= "A" && letter <= "F" },
  { id: "g", label: "G–M", test: (letter) => letter >= "G" && letter <= "M" },
  { id: "n", label: "N–T", test: (letter) => letter >= "N" && letter <= "T" },
  { id: "u", label: "U–Z", test: (letter) => letter >= "U" && letter <= "Z" },
  { id: "zh", label: "其他", test: (letter) => !/^[A-Z]$/.test(letter) },
];

export type SkillGroupId = "all" | "a" | "g" | "n" | "u" | "zh";

interface Props {
  view: SkillsView | null;
  loading: boolean;
  query: string;
  group: SkillGroupId;
  activeIndex: number;
  onGroup: (group: SkillGroupId) => void;
  onHover: (index: number) => void;
  /** Enter: copy `/name` (or paste when Ctrl+Enter). */
  onCopy: (skill: SkillItem) => void;
  onPaste: (skill: SkillItem) => void;
  onOpenFile: (skill: SkillItem) => void;
  onRefresh: () => void;
}

/** The backend sends the first letter of each name ("#" for Chinese etc.). */
function groupOf(skill: SkillItem): string {
  return GROUPS.find((group) => group.test(skill.letter))?.id ?? "zh";
}

/** Filtered by the typed text and the side group, in the sheet's order. */
export function filterSkills(view: SkillsView | null, group: SkillGroupId, query: string): SkillItem[] {
  const needle = query.trim().toLocaleLowerCase();
  const words = needle.split(/\s+/).filter(Boolean);
  return (view?.skills ?? []).filter((skill) => {
    if (group !== "all" && groupOf(skill) !== group) return false;
    if (!words.length) return true;
    const haystack = `${skill.name} ${skill.description} ${skill.plugin ?? ""}`.toLocaleLowerCase();
    return words.every((word) => haystack.includes(word));
  });
}

/** "Skills 速查": the installed agent skills, one compact row each. */
export function SkillsBoard({
  view,
  loading,
  query,
  group,
  activeIndex,
  onGroup,
  onHover,
  onCopy,
  onPaste,
  onOpenFile,
  onRefresh,
}: Props) {
  const listRef = useRef<HTMLUListElement>(null);
  const [expanded, setExpanded] = useState(false);
  const skills = useMemo(() => filterSkills(view, group, query), [view, group, query]);

  useEffect(() => {
    const node = listRef.current?.children[activeIndex] as HTMLElement | undefined;
    node?.scrollIntoView({ block: "nearest" });
  }, [activeIndex, skills.length]);

  const counts = useMemo(() => {
    const map: Record<string, number> = { all: view?.skills.length ?? 0 };
    for (const id of ["a", "g", "n", "u", "zh"]) {
      map[id] = (view?.skills ?? []).filter((skill) => groupOf(skill) === id).length;
    }
    return map;
  }, [view]);

  if (loading && !view) {
    return <div className="empty">正在读取技能…</div>;
  }

  return (
    <div className="skills-sheet">
      <nav className="skills-groups" aria-label="技能分组">
        {[{ id: "all", label: "全部" }, ...GROUPS.map((g) => ({ id: g.id, label: g.label }))].map((item) => (
          <button
            key={item.id}
            type="button"
            className={cx("skill-group", group === item.id && "is-on")}
            aria-pressed={group === item.id}
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => onGroup(item.id as SkillGroupId)}
          >
            {item.label}
            <span className="skill-group-count">{counts[item.id] ?? 0}</span>
          </button>
        ))}
        <span className="spacer" />
        <button
          type="button"
          className="skill-group"
          title="重新读取 SKILL.md"
          onMouseDown={(event) => event.preventDefault()}
          onClick={onRefresh}
        >
          刷新
        </button>
        <button
          type="button"
          className={cx("skill-group", expanded && "is-on")}
          aria-pressed={expanded}
          title="显示完整描述"
          onMouseDown={(event) => event.preventDefault()}
          onClick={() => setExpanded((value) => !value)}
        >
          {expanded ? "紧凑" : "详细"}
        </button>
      </nav>

      {skills.length === 0 ? (
        <div className="empty">
          <p className="empty-title">
            {query.trim() ? `没有匹配「${query.trim()}」的技能` : "没有找到已安装的技能"}
          </p>
          <p className="empty-hint">
            会读取 ~/.agents/skills、~/.zcode/skills 以及 ZCode 插件的 skills 目录里的 SKILL.md。
            新装了技能后点“刷新”。
          </p>
          {view && view.roots.length > 0 && (
            <p className="hint path-hint">已扫描：{view.roots.map((root) => root.path).join("；")}</p>
          )}
        </div>
      ) : (
        <ul className={cx("skills-list", expanded && "is-detailed")} ref={listRef} role="listbox" aria-label="技能">
          {skills.map((skill, index) => (
            <li
              key={`${skill.name}@${skill.plugin ?? ""}`}
              id={`skill-${index}`}
              role="option"
              aria-selected={index === activeIndex}
              className={cx("skill", index === activeIndex && "is-active")}
              onMouseMove={() => {
                if (index !== activeIndex) onHover(index);
              }}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => onCopy(skill)}
              onDoubleClick={() => onPaste(skill)}
            >
              <span className="skill-name">
                <span className="skill-slash">/</span>
                <Highlight text={skill.name} query={query} />
              </span>
              {skill.plugin && <span className="kind">{skill.plugin}</span>}
              <span className="skill-desc">
                <Highlight text={skill.description || "（没有描述）"} query={query} />
              </span>
              {index === activeIndex && (
                <span className="clip-actions is-visible">
                  <button
                    type="button"
                    className="button ghost small"
                    tabIndex={-1}
                    title="复制 /name（Enter）"
                    onClick={(event) => {
                      event.stopPropagation();
                      onCopy(skill);
                    }}
                  >
                    复制
                  </button>
                  <button
                    type="button"
                    className="button ghost small"
                    tabIndex={-1}
                    title="把 /name 直接粘到原窗口（Ctrl+Enter）"
                    onClick={(event) => {
                      event.stopPropagation();
                      onPaste(skill);
                    }}
                  >
                    粘贴
                  </button>
                  <button
                    type="button"
                    className="button ghost small"
                    tabIndex={-1}
                    title="打开 SKILL.md"
                    onClick={(event) => {
                      event.stopPropagation();
                      onOpenFile(skill);
                    }}
                  >
                    打开
                  </button>
                </span>
              )}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
