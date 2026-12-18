import type { RefObject } from "react";
import { cx } from "../lib/dom";

interface Props {
  inputRef: RefObject<HTMLInputElement | null>;
  query: string;
  placeholder: string;
  /** Accessible name of the search box for the current view. */
  ariaLabel: string;
  ariaControls: string;
  ariaActiveDescendant: string | undefined;
  composing: boolean;
  onQueryChange: (value: string) => void;
  pinned: boolean;
  onTogglePinned: () => void;
  hotkey: string;
  onOpenSettings: () => void;
}

/** The search box plus the two header buttons (pin, settings). */
export function TopBar({
  inputRef,
  query,
  placeholder,
  ariaLabel,
  ariaControls,
  ariaActiveDescendant,
  composing,
  onQueryChange,
  pinned,
  onTogglePinned,
  hotkey,
  onOpenSettings,
}: Props) {
  return (
    <header className="search">
      <svg className="search-icon" viewBox="0 0 24 24" aria-hidden="true">
        <circle cx="10.5" cy="10.5" r="6" />
        <path d="M15 15l4.5 4.5" />
      </svg>
      <input
        ref={inputRef}
        value={query}
        autoFocus
        spellCheck={false}
        placeholder={placeholder}
        aria-label={ariaLabel}
        aria-controls={ariaControls}
        aria-activedescendant={ariaActiveDescendant}
        onChange={(e) => onQueryChange(e.target.value)}
      />
      {composing && <span className="composing">输入中</span>}
      <button
        type="button"
        className={cx("icon-button", pinned && "is-on")}
        title={pinned ? "已钉住：切换窗口时不再自动关闭（点一下取消）" : "钉住：切换窗口时保持打开"}
        aria-label="钉住"
        aria-pressed={pinned}
        onMouseDown={(e) => e.preventDefault()}
        onClick={onTogglePinned}
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="M9 4h6l-1 6 3 3v2H7v-2l3-3-1-6z" />
          <path d="M12 15v5" />
        </svg>
      </button>
      <button
        type="button"
        className="icon-button"
        title={`设置：快捷键（当前 ${hotkey}）、剪贴板、便签、开机启动`}
        aria-label="设置"
        onMouseDown={(e) => e.preventDefault()}
        onClick={onOpenSettings}
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <circle cx="12" cy="12" r="3" />
          <path d="M12 3v2.2M12 18.8V21M4.9 4.9l1.6 1.6M17.5 17.5l1.6 1.6M3 12h2.2M18.8 12H21M4.9 19.1l1.6-1.6M17.5 6.5l1.6-1.6" />
        </svg>
      </button>
    </header>
  );
}
