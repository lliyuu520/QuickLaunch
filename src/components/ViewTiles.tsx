import { CLIPBOARD_GLYPH, NOTES_GLYPH, QR_GLYPH, SKILLS_GLYPH } from "./ResultList";
import { cx } from "../lib/dom";

export type TileView = "search" | "history" | "notes" | "skills";

interface Props {
  /** The view currently shown; its tile lights up. */
  view: TileView;
  onClipboard: () => void;
  onNotes: () => void;
  onSkills: () => void;
  /** QR: encodes the search text, or asks for it when the box is empty. */
  onQr: () => void;
}

/**
 * The built-in views as one always-present row of tiles under the search
 * box: same icon-over-name blocks as the pinned dock, so 便签 / 剪贴板 /
 * 技能 / 二维码 are one click away in every view. Typed prefixes ("c ", …)
 * stay available but are no longer the only way in.
 */
export function ViewTiles({ view, onClipboard, onNotes, onSkills, onQr }: Props) {
  const tiles = [
    { id: "notes" as const, name: "便签", glyph: NOTES_GLYPH, title: "便签", run: onNotes },
    { id: "history" as const, name: "剪贴板", glyph: CLIPBOARD_GLYPH, title: "剪贴板历史", run: onClipboard },
    { id: "skills" as const, name: "技能", glyph: SKILLS_GLYPH, title: "技能速查", run: onSkills },
    { id: "qr" as const, name: "二维码", glyph: QR_GLYPH, title: "把搜索框里的内容生成二维码", run: onQr },
  ];
  return (
    <nav className="view-tiles" aria-label="内置视图">
      {tiles.map((tile) => {
        const on = tile.id !== "qr" && view === tile.id;
        return (
          <button
            key={tile.id}
            type="button"
            className={cx("view-tile", on && "is-on")}
            title={on ? `${tile.title}（再点一下回到启动列表）` : tile.title}
            aria-label={tile.name}
            aria-pressed={tile.id === "qr" ? undefined : on}
            tabIndex={-1}
            onMouseDown={(event) => event.preventDefault()}
            onClick={tile.run}
          >
            <span className="dock-icon">{tile.glyph}</span>
            <span className="dock-name">{tile.name}</span>
          </button>
        );
      })}
    </nav>
  );
}
