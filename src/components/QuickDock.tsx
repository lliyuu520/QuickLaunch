import type { LauncherEntry } from "../lib/types";
import { DOCK_SHORTCUT_KEYS, DOCK_SLOTS } from "../lib/dock";
import { GLYPHS } from "./KindGlyph";

const PLUS_GLYPH = (
  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.7} strokeLinecap="round">
    <path d="M12 6.5v11M6.5 12h11" />
  </svg>
);

/** "×" on the hovered slot: unpin, so the program returns to the list. */
const UNPIN_GLYPH = (
  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={2} strokeLinecap="round">
    <path d="M7 7l10 10M17 7L7 17" />
  </svg>
);

interface Props {
  /** Pinned entries in display order; only the first DOCK_SLOTS are shown. */
  entries: LauncherEntry[];
  icons: Record<string, string | null>;
  onLaunch: (entry: LauncherEntry) => void;
  /** Unpins a program straight from its slot (it drops back into the list). */
  onUnpin: (entry: LauncherEntry) => void;
  /** An empty slot opens the entry manager, where a program can be pinned. */
  onAdd: () => void;
}

/**
 * Two rows of pinned programs above the launch list, laid out as an icon grid:
 * icon on top, name underneath, no card frame. Unused slots are faint
 * placeholders so the space stays reserved before anything is pinned.
 */
export function QuickDock({ entries, icons, onLaunch, onUnpin, onAdd }: Props) {
  const shown = entries.slice(0, DOCK_SLOTS);
  return (
    <div className="dock" role="group" aria-label="常用程序（置顶）">
      {shown.map((entry, index) => {
        const icon = icons[entry.id];
        const shortcut = `Alt+${DOCK_SHORTCUT_KEYS[index]}`;
        return (
          <div key={entry.id} className="dock-item">
            <button
              type="button"
              className="dock-launch"
              title={`${entry.name}\n${entry.target}\n搜索框为空时按 ${shortcut} 启动`}
              aria-keyshortcuts={shortcut}
              tabIndex={-1}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => onLaunch(entry)}
            >
              <span className="dock-icon">
                {icon ? <img src={icon} alt="" draggable={false} /> : GLYPHS[entry.kind]}
              </span>
              <span className="dock-name">{entry.name}</span>
            </button>
            <button
              type="button"
              className="dock-unpin"
              title={`取消置顶 ${entry.name}`}
              aria-label={`取消置顶 ${entry.name}`}
              tabIndex={-1}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => onUnpin(entry)}
            >
              {UNPIN_GLYPH}
            </button>
          </div>
        );
      })}
      {Array.from({ length: DOCK_SLOTS - shown.length }, (_, index) =>
        index === 0 ? (
          <button
            key="empty-add"
            type="button"
            className="dock-item is-add"
            title="置顶（Ctrl+P）的程序会出现在这里；点一下打开入口管理"
            aria-label="添加常用程序"
            tabIndex={-1}
            onMouseDown={(event) => event.preventDefault()}
            onClick={onAdd}
          >
            <span className="dock-icon">{PLUS_GLYPH}</span>
            <span className="dock-name">添加</span>
          </button>
        ) : (
          <span key={`empty-${index}`} className="dock-slot" aria-hidden="true" />
        ),
      )}
    </div>
  );
}

if (import.meta.vitest) {
  const { it, expect } = import.meta.vitest;
  it("advertises the matching Alt digit on each launch button, not on empty slots", async () => {
    const { renderToStaticMarkup } = await import("react-dom/server");
    const programs: LauncherEntry[] = Array.from({ length: 10 }, (_, i) => ({
      id: String(i), name: `Program [${i}]`, kind: "program", target: "demo.exe",
      keywords: [], pinned: true, useCount: 0,
    }));
    const noop = () => {};
    const render = (entries: LauncherEntry[]) => renderToStaticMarkup(
      <QuickDock entries={entries} icons={{}} onLaunch={noop} onUnpin={noop} onAdd={noop} />,
    );
    const buttons = render(programs).match(/<button\b[^>]*\baria-keyshortcuts="[^"]+"[^>]*>/g) ?? [];
    expect(buttons).toHaveLength(10);
    Array.from("1234567890").forEach((key, i) => {
      expect(buttons[i]).toContain(programs[i].name);
      expect(buttons[i]).toContain(`aria-keyshortcuts="Alt+${key}"`);
      expect(buttons[i]).toMatch(new RegExp(`title="[^"]*Alt\\+${key}[^"]*"`));
    });
    expect(render([])).not.toContain("aria-keyshortcuts");
  });
}
