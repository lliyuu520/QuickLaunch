/**
 * Returns from a settings/management screen to the launcher list. Deliberately
 * a header control rather than a footer button: it sits where the search box
 * is on the main screen, and Esc stays a separate, global "close window".
 */
export function BackButton({ onBack, label = "返回" }: { onBack: () => void; label?: string }) {
  return (
    <button
      type="button"
      className="icon-button back-button"
      title={label === "返回" ? "返回主界面（Esc 关闭窗口）" : `${label}（Esc 关闭窗口）`}
      aria-label={label}
      onMouseDown={(e) => e.preventDefault()}
      onClick={onBack}
    >
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path d="M14.5 5.5L8 12l6.5 6.5" />
      </svg>
    </button>
  );
}
