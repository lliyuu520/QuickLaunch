import type { ActionItem } from "../lib/types";
import { cx } from "../lib/dom";

interface Props {
  menu: { items: ActionItem[]; index: number };
  onHover: (index: number) => void;
  onRun: (action: ActionItem) => void;
}

/** Ctrl+K menu over the selected row. */
export function ActionMenu({ menu, onHover, onRun }: Props) {
  return (
    <div className="action-menu" role="menu" aria-label="更多操作">
      {menu.items.length > 0 && (
        <p className="action-menu-title">操作</p>
      )}
      <ul>
        {menu.items.map((item, index) => (
          <li key={item.id}>
            <button
              type="button"
              role="menuitem"
              className={cx("action-item", index === menu.index && "is-active", item.danger && "danger-text")}
              onMouseMove={() => onHover(index)}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => onRun(item)}
            >
              <span>{item.label}</span>
              {item.hint && <kbd>{item.hint}</kbd>}
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}
