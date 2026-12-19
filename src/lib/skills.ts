import { matchesPinyin } from "./pinyin";
import type { SkillCategory, SkillItem, SkillsView } from "./types";

export const DEFAULT_SKILL_GROUP = "top";
export const PASSIVE_GROUP_ID = "__passive";

export function defaultSkillGroup(view: SkillsView | null): string | null {
  if (!view) return DEFAULT_SKILL_GROUP;
  const hasTopCategory = view.categories.some((category) => category.id === DEFAULT_SKILL_GROUP);
  const hasTopSkill = view.skills.some((skill) => skill.category === DEFAULT_SKILL_GROUP && !skill.passive);
  return hasTopCategory && hasTopSkill ? DEFAULT_SKILL_GROUP : null;
}

export function matchesSkillText(skill: SkillItem, query: string): boolean {
  const words = query.trim().toLocaleLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return true;
  const aliases = skill.aliases ?? [];
  const text = [
    skill.name,
    skill.description,
    skill.short,
    skill.detail,
    skill.tag,
    skill.plugin,
    ...aliases,
  ]
    .join(" ")
    .toLocaleLowerCase();
  const pinyinTargets = [skill.name, skill.tag, skill.short, ...aliases].filter(Boolean);
  return words.every(
    (word) => text.includes(word) || pinyinTargets.some((name) => matchesPinyin({ name }, word)),
  );
}

/** The card's headline: the Chinese command word when the layout has one, the
 * folder name otherwise. The folder name stays searchable and sits in the tooltip. */
export function skillTitle(skill: SkillItem): string {
  return skill.tag || skill.name;
}

export function visibleSkillGroup(view: SkillsView | null, group: string | null): string | null {
  if (!view) return group;
  return view.categories.some((category) => category.id === group) ? group : null;
}

/** Counts passive/merged skills currently folded away in the unqueried view. */
export function hiddenPassiveCount(view: SkillsView | null, group: string | null, query: string): number {
  if (!view || query.trim()) return 0;
  const selectedGroup = visibleSkillGroup(view, group);
  return view.skills.filter(
    (skill) => skill.passive && (selectedGroup === null || skill.category === selectedGroup),
  ).length;
}

/** One ordered list for card rendering, highlighting and keyboard actions.
 * When `query` is non-empty, searches across every group (including passive skills). */
export function visibleSkillItems(
  view: SkillsView | null,
  group: string | null,
  query: string,
  showPassive = false,
): SkillItem[] {
  if (!view) return [];
  const rank = new Map(view.categories.map((category, index) => [category.id, index]));
  const searching = query.trim().length > 0;
  const selectedGroup = visibleSkillGroup(view, group);
  return view.skills
    .filter((skill) => {
      if (searching) return matchesSkillText(skill, query);
      if (!showPassive && skill.passive) return false;
      return selectedGroup === null || skill.category === selectedGroup;
    })
    .sort((a, b) => {
      const passiveOrder = Number(Boolean(a.passive)) - Number(Boolean(b.passive));
      if (passiveOrder !== 0) return passiveOrder;
      return (
        (rank.get(a.category) ?? rank.size) - (rank.get(b.category) ?? rank.size) ||
        a.order - b.order ||
        a.name.localeCompare(b.name)
      );
    });
}

export function selectedSkillIndex(skills: SkillItem[], path: string | null): number {
  return Math.max(0, skills.findIndex((skill) => skill.path === path));
}

export function skillColumns(
  skills: SkillItem[],
  categories: SkillCategory[],
  splitPassive = false,
) {
  const byCategory = new Map<string, { skill: SkillItem; index: number }[]>();
  const passiveRows: { skill: SkillItem; index: number }[] = [];

  skills.forEach((skill, index) => {
    if (splitPassive && skill.passive) {
      passiveRows.push({ skill, index });
      return;
    }
    const rows = byCategory.get(skill.category) ?? [];
    rows.push({ skill, index });
    byCategory.set(skill.category, rows);
  });

  const columns = categories.flatMap((category) => {
    const rows = byCategory.get(category.id);
    return rows ? [{ category, skills: rows }] : [];
  });

  if (passiveRows.length > 0) {
    columns.push({
      category: {
        id: PASSIVE_GROUP_ID,
        title: "被动自动触发 / 已合并",
        color: "",
        background: "",
      },
      skills: passiveRows,
    });
  }

  return columns;
}

if (import.meta.vitest) {
  const { expect, it } = import.meta.vitest;
  const skill = (
    name: string,
    path: string,
    category: string,
    order: number,
    extra: Partial<SkillItem> = {},
  ): SkillItem => ({
    name,
    path,
    category,
    order,
    short: "",
    plugin: null,
    description: "",
    detail: "详细示例",
    tag: "",
    aliases: [],
    passive: false,
    slash: "",
    letter: "",
    dir: "",
    ...extra,
  });

  const topOne = skill("grilling", "p-top", "top", 10, { tag: "盘一下", aliases: ["盘一下", "拷问"] });
  const devActive = skill("to-spec", "p-dev", "dev", 20, { short: "汇总结论产出 Spec" });
  const devPassive = skill("diagnosing-bugs", "p-passive", "dev", 210, {
    short: "疑难 Bug 先查根因",
    passive: true,
    aliases: ["排障"],
  });
  const otherOne = skill("custom", "p-other", "other", 1, { short: "中文摘要" });
  const view: SkillsView = {
    skills: [devPassive, otherOne, devActive, topOne],
    categories: ["top", "dev", "other"].map((id) => ({ id, title: id, color: "", background: "" })),
    roots: [],
    layoutPath: "",
  };

  it("defaults to top when available and falls back to all otherwise", () => {
    expect(defaultSkillGroup(view)).toBe("top");
    expect(defaultSkillGroup({ ...view, skills: [devActive] })).toBeNull();
  });

  it("hides passive skills while browsing, keeps indexes aligned, and includes them when expanded", () => {
    const activeAll = visibleSkillItems(view, null, "");
    expect(activeAll).toEqual([topOne, devActive, otherOne]);
    expect(hiddenPassiveCount(view, null, "")).toBe(1);
    expect(hiddenPassiveCount(view, "top", "")).toBe(0);

    const expanded = visibleSkillItems(view, null, "", true);
    expect(expanded).toEqual([topOne, devActive, otherOne, devPassive]);
    expect(
      skillColumns(expanded, view.categories, true).flatMap((column) =>
        column.skills.map(({ skill: row, index }) => expanded[index] === row),
      ),
    ).toEqual([true, true, true, true]);
  });

  it("titles a card by its Chinese tag, falling back to the folder name", () => {
    expect(skillTitle(topOne)).toBe("盘一下");
    expect(skillTitle(otherOne)).toBe("custom");
  });

  it("searches across all groups including passive skills and matches Chinese aliases & pinyin", () => {
    expect(visibleSkillItems(view, "top", "排障")).toEqual([devPassive]);
    expect(visibleSkillItems(view, "top", "py")).toEqual([topOne]);
    expect(visibleSkillItems(view, "top", "panyixia")).toEqual([topOne]);
    expect(visibleSkillItems(view, "top", "grilling")).toEqual([topOne]);
    expect(visibleSkillItems(view, "top", "中文摘要 详细")).toEqual([otherOne]);
    expect(hiddenPassiveCount(view, "dev", "排障")).toBe(0);
  });

  it("locates exact results across filters and falls back for deleted categories", () => {
    expect(selectedSkillIndex(visibleSkillItems(view, null, ""), otherOne.path)).toBe(2);
    expect(selectedSkillIndex(visibleSkillItems(view, "dev", ""), otherOne.path)).toBe(0);
    expect(visibleSkillItems(view, "deleted", "")).toHaveLength(3);
  });
}
