import { useLayoutEffect, type ReactElement } from "react";
import type { FileHit, LauncherEntry, NoteItem, SkillItem } from "../lib/types";
import { KIND_LABEL } from "../lib/types";
import { cx } from "../lib/dom";
import { calcRowText, noteRowText, rowDomId, type ListRow } from "../lib/commands";
import { skillTitle } from "../lib/skills";
import { Highlight } from "./Highlight";
import { GLYPHS } from "./KindGlyph";
import { useVisibleRows } from "./VisibleRows";

const COMMON = {
  viewBox: "0 0 24 24",
  fill: "none",
  stroke: "currentColor",
  strokeWidth: 1.7,
  strokeLinecap: "round" as const,
  strokeLinejoin: "round" as const,
};

export const CLIPBOARD_GLYPH: ReactElement = (
  <svg {...COMMON}>
    <rect x="5" y="4.5" width="14" height="15" rx="2" />
    <path d="M9 9.5h6M9 13h6M9 16.5h3" />
  </svg>
);

export const NOTES_GLYPH: ReactElement = (
  <svg {...COMMON}>
    <path d="M6 3.5h8.5L19 8v12.5H6z" />
    <path d="M14 3.5V8h5M9 12h6M9 15.5h4" />
  </svg>
);

export const SKILLS_GLYPH: ReactElement = (
  <svg {...COMMON}>
    <path d="M12 3.5l2.2 4.6 5 .7-3.6 3.5.9 5-4.5-2.4-4.5 2.4.9-5-3.6-3.5 5-.7z" />
  </svg>
);

const CALC_GLYPH: ReactElement = (
  <svg {...COMMON}>
    <rect x="5" y="3.5" width="14" height="17" rx="2" />
    <path d="M8.5 8h7M8.5 12h1M12 12h1M15.5 12h1M8.5 16h1M12 16h1M15.5 16h1" />
  </svg>
);

const SEARCH_GLYPH: ReactElement = (
  <svg {...COMMON}>
    <circle cx="10.5" cy="10.5" r="6" />
    <path d="M15 15l4.5 4.5" />
  </svg>
);

const FILE_GLYPH: ReactElement = (
  <svg {...COMMON}>
    <path d="M6 3.5h8l4 4v13H6z" />
    <path d="M14 3.5v4h4" />
  </svg>
);

export const QR_GLYPH: ReactElement = (
  <svg {...COMMON}>
    <rect x="4" y="4" width="6" height="6" rx="0.8" />
    <rect x="14" y="4" width="6" height="6" rx="0.8" />
    <rect x="4" y="14" width="6" height="6" rx="0.8" />
    <path d="M14 14h2v2h-2zM18 14h2v2h-2zM14 18h2v2h-2z" fill="currentColor" stroke="none" />
  </svg>
);

const PIN_GLYPH: ReactElement = (
  <svg {...COMMON}>
    <path d="M9 3.5h6M10 3.5v5l-2.5 3.5h9L14 8.5v-5M12 12v8.5" />
  </svg>
);

const SYSTEM_GLYPH: ReactElement = (
  <svg {...COMMON}>
    <rect x="3.5" y="5" width="17" height="11" rx="1.5" />
    <path d="M8 19.5h8M12 16v3.5" />
  </svg>
);

interface Props {
  rows: ListRow[];
  icons: Record<string, string | null>;
  query: string;
  activeIndex: number;
  onHover: (index: number) => void;
  onActivate: (row: ListRow) => void;
  /** Pins or unpins a program straight from its row. */
  onTogglePin?: (entry: LauncherEntry) => void;
}

export function ResultList({ rows, icons, query, activeIndex, onHover, onActivate, onTogglePin }: Props) {
  // Two single-line labels (14px + 12px at 1.45), padding and borders.
  const { listProps, size, revealActive, renderRows } = useVisibleRows(rows, activeIndex, 55.7, "parent");
  useLayoutEffect(revealActive, [revealActive, activeIndex, rows]);

  return (
    <ul className="results" {...listProps} role="listbox" aria-label="搜索结果">
      {renderRows((row, index) => {
        const active = index === activeIndex;
        return (
          <li
            key={rowDomId(row)}
            id={rowDomId(row)}
            role="option"
            aria-selected={active}
            aria-posinset={size ? index + 1 : undefined}
            aria-setsize={size}
            className={cx("result", active && "is-active")}
            onMouseMove={() => {
              if (index !== activeIndex) onHover(index);
            }}
            onMouseDown={(event) => {
              // Keep keyboard focus in the search input so the window does not
              // treat the click as focus loss.
              event.preventDefault();
            }}
            onClick={() => onActivate(row)}
          >
            {row.type === "command" ? (
              <CommandRow row={row} query={query} />
            ) : row.type === "note" ? (
              <NoteRow note={row.note} query={query} />
            ) : row.type === "skill" ? (
              <SkillRow skill={row.skill} query={query} />
            ) : row.type === "system" ? (
              <SystemRow row={row} query={query} />
            ) : row.type === "calc" ? (
              <CalcRow row={row} />
            ) : row.type === "quicklink" ? (
              <QuicklinkRow row={row} />
            ) : row.type === "qr" ? (
              <QrRow row={row} />
            ) : row.type === "file" ? (
              <FileRow hit={row.hit} query={query} />
            ) : row.type === "search" ? (
              <SearchRow row={row} />
            ) : row.type === "clip" ? (
              <ClipRow row={row} query={query} />
            ) : (
              <EntryRow
                entry={row.entry}
                icon={icons[row.entry.id]}
                query={query}
                active={active}
                onTogglePin={onTogglePin}
              />
            )}
          </li>
        );
      })}
    </ul>
  );
}

function CommandRow({
  row,
  query,
}: {
  row: Extract<ListRow, { type: "command" }>;
  query: string;
}) {
  return (
    <>
      <span className="result-icon is-command">
        {row.command.id === "notes"
          ? NOTES_GLYPH
          : row.command.id === "skills"
            ? SKILLS_GLYPH
            : CLIPBOARD_GLYPH}
      </span>
      <span className="result-main">
        <span className="result-name">
          <Highlight text={row.command.name} query={query} />
        </span>
        <span className="result-sub">{row.command.description}</span>
      </span>
      <span className="result-meta">
        <span className="kind">内置</span>
      </span>
    </>
  );
}

function NoteRow({ note, query }: { note: NoteItem; query: string }) {
  const { title, subtitle } = noteRowText(note);
  return (
    <>
      <span className="result-icon is-command">{NOTES_GLYPH}</span>
      <span className="result-main">
        <span className="result-name">
          <Highlight text={title} query={query} />
        </span>
        <span className="result-sub">
          {subtitle ? <Highlight text={subtitle} query={query} /> : "（空白便签）"}
        </span>
      </span>
      <span className="result-meta">
        {note.pinned && <span className="badge">置顶</span>}
        <span className="kind">便签</span>
      </span>
    </>
  );
}

function SkillRow({ skill, query }: { skill: SkillItem; query: string }) {
  return (
    <>
      <span className="result-icon is-command">{SKILLS_GLYPH}</span>
      <span className="result-main">
        <span className="result-name">
          <Highlight text={skillTitle(skill)} query={query} />
        </span>
        <span className="result-sub">
          <Highlight text={skill.description || "（没有描述）"} query={query} />
        </span>
      </span>
      <span className="result-meta">
        {skill.plugin && <span className="kind">{skill.plugin}</span>}
        <span className="kind">技能</span>
      </span>
    </>
  );
}

function CalcRow({ row }: { row: Extract<ListRow, { type: "calc" }> }) {
  const { title, subtitle } = calcRowText(row.result);
  return (
    <>
      <span className="result-icon is-command">{CALC_GLYPH}</span>
      <span className="result-main">
        <span className="result-name is-calc">{title}</span>
        <span className="result-sub">{subtitle}</span>
      </span>
      <span className="result-meta">
        <span className="kind">回车复制</span>
      </span>
    </>
  );
}

function QuicklinkRow({ row }: { row: Extract<ListRow, { type: "quicklink" }> }) {
  return (
    <>
      <span className="result-icon is-command">{SEARCH_GLYPH}</span>
      <span className="result-main">
        <span className="result-name">{row.label}</span>
        <span className="result-sub">{row.target}</span>
      </span>
      <span className="result-meta">
        <span className="kind">快捷链接</span>
      </span>
    </>
  );
}

function QrRow({ row }: { row: Extract<ListRow, { type: "qr" }> }) {
  return (
    <>
      <span className="result-icon is-command">{QR_GLYPH}</span>
      <span className="result-main">
        <span className="result-name">生成二维码</span>
        <span className="result-sub">{row.text}</span>
      </span>
      <span className="result-meta">
        <span className="kind">二维码</span>
      </span>
    </>
  );
}

function FileRow({ hit, query }: { hit: FileHit; query: string }) {
  const dir = hit.path.slice(0, Math.max(0, hit.path.length - hit.name.length - 1));
  return (
    <>
      <span className="result-icon is-command">{FILE_GLYPH}</span>
      <span className="result-main">
        <span className="result-name">
          <Highlight text={hit.name} query={query} />
        </span>
        <span className="result-sub">{dir}</span>
      </span>
      <span className="result-meta">
        <span className="kind">文件</span>
      </span>
    </>
  );
}

function SearchRow({ row }: { row: Extract<ListRow, { type: "search" }> }) {
  return (
    <>
      <span className="result-icon is-command">{SEARCH_GLYPH}</span>
      <span className="result-main">
        <span className="result-name">用网页搜索「{row.query.trim()}」</span>
        <span className="result-sub">找不到匹配时，在浏览器里搜</span>
      </span>
      <span className="result-meta">
        <span className="kind">网页搜索</span>
      </span>
    </>
  );
}

function SystemRow({
  row,
  query,
}: {
  row: Extract<ListRow, { type: "system" }>;
  query: string;
}) {
  return (
    <>
      <span className="result-icon is-command">{SYSTEM_GLYPH}</span>
      <span className="result-main">
        <span className="result-name">
          <Highlight text={row.command.name} query={query} />
        </span>
        <span className="result-sub">{row.command.description}</span>
      </span>
      <span className="result-meta">
        <span className="kind">系统</span>
      </span>
    </>
  );
}

/** The keyword the query hit, shown as a badge so the match is explainable. */
function hitKeywordFor(entry: LauncherEntry, query: string): string | null {
  const needle = query.trim().toLocaleLowerCase();
  if (!needle) return null;
  if (entry.name.toLocaleLowerCase().includes(needle)) return null;
  const hit = entry.keywords.find((keyword) => keyword.toLocaleLowerCase().includes(needle));
  return hit ?? null;
}

/** A recent clipboard text found by the launch search. */
function ClipRow({ row, query }: { row: Extract<ListRow, { type: "clip" }>; query: string }) {
  return (
    <>
      <span className="result-icon is-command">{CLIPBOARD_GLYPH}</span>
      <span className="result-main">
        <span className="result-name is-clip-preview">
          <Highlight text={row.clip.preview} query={query} />
        </span>
        <span className="result-sub">来自 {row.clip.source}</span>
      </span>
      <span className="result-meta">
        <span className="kind">剪贴板</span>
      </span>
    </>
  );
}

function EntryRow({
  entry,
  icon,
  query,
  active,
  onTogglePin,
}: {
  entry: LauncherEntry;
  icon: string | null | undefined;
  query: string;
  active: boolean;
  onTogglePin?: (entry: LauncherEntry) => void;
}) {
  const hitKeyword = hitKeywordFor(entry, query);
  return (
    <>
      <span className="result-icon">
        {icon ? <img src={icon} alt="" draggable={false} loading="lazy" /> : GLYPHS[entry.kind]}
      </span>
      <span className="result-main">
        <span className="result-name">
          <Highlight text={entry.name} query={query} />
        </span>
        <span className="result-sub">{entry.target}</span>
      </span>
      <span className="result-meta">
        {entry.pinned && <span className="badge">置顶</span>}
        {hitKeyword && <span className="kind is-hit">关键词 {hitKeyword}</span>}
        <span className="kind">{KIND_LABEL[entry.kind]}</span>
        {onTogglePin && (active || entry.pinned) && (
          <button
            type="button"
            className={cx("pin-button", entry.pinned && "is-on")}
            title={entry.pinned ? "取消置顶（Ctrl+P）" : "置顶，排到最上面（Ctrl+P）"}
            aria-label={entry.pinned ? `取消置顶 ${entry.name}` : `置顶 ${entry.name}`}
            aria-pressed={entry.pinned}
            tabIndex={-1}
            onMouseDown={(event) => event.preventDefault()}
            onClick={(event) => {
              // The row click launches the program; this is a pin, not a launch.
              event.stopPropagation();
              onTogglePin(entry);
            }}
          >
            {PIN_GLYPH}
          </button>
        )}
      </span>
    </>
  );
}

if (import.meta.vitest) {
  const { it, expect } = import.meta.vitest;

  it("keeps the active descendant and its neighbours without mounting every launch result", async () => {
    const { renderToStaticMarkup } = await import("react-dom/server");
    const rows = Array.from({ length: 500 }, (_, i): ListRow => ({
      type: "entry",
      entry: { id: String(i), kind: "program", name: `App ${i}`, target: "app.exe", keywords: [], pinned: false, useCount: 0 },
    }));
    const render = (rows: ListRow[], activeIndex: number) => renderToStaticMarkup(
      <ResultList rows={rows} icons={{}} query="" activeIndex={activeIndex} onHover={() => {}} onActivate={() => {}} />,
    );
    const options = render(rows, 499).match(/<li [^>]*role="option"[^>]*>/g) ?? [];
    expect(options.length).toBeLessThan(50);
    expect(options.at(-2)).toContain('id="result-498"');
    expect(options.at(-1)).toContain('id="result-499"');
    expect(options.at(-1)).toContain('aria-selected="true"');
    expect(options.at(-1)).toContain('aria-posinset="500"');
    expect(options.at(-1)).toContain('aria-setsize="500"');
    expect(render(rows.slice(0, 12), 0).match(/role="option"/g)).toHaveLength(12);
  });
}
