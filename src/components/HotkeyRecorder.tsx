import { useState } from "react";

/**
 * Captures the next key combination the user presses and turns it into a
 * config accelerator string ("Ctrl+Alt+K"). Purely textual editing is also
 * allowed; this just removes the need to remember the exact spelling.
 */
const MODIFIER_KEYS = new Set(["Control", "Alt", "Shift", "Meta", "AltGraph"]);

const CODE_NAMES: Record<string, string> = {
  Space: "Space",
  Enter: "Enter",
  Tab: "Tab",
  Escape: "Esc",
  Backquote: "`",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Backslash: "\\",
  Semicolon: ";",
  Quote: "'",
  Comma: ",",
  Period: ".",
  Slash: "/",
  ArrowUp: "Up",
  ArrowDown: "Down",
  ArrowLeft: "Left",
  ArrowRight: "Right",
  Home: "Home",
  End: "End",
  PageUp: "PageUp",
  PageDown: "PageDown",
  Insert: "Insert",
  Delete: "Delete",
  Backspace: "Backspace",
};

export function acceleratorFromEvent(event: {
  code: string;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  metaKey: boolean;
}): { accelerator: string | null; error: string | null } {
  if (MODIFIER_KEYS.has(event.code)) {
    return { accelerator: null, error: null };
  }
  const key = keyName(event.code);
  if (!key) {
    return { accelerator: null, error: `不支持的按键：${event.code}` };
  }
  const parts: string[] = [];
  if (event.ctrlKey) parts.push("Ctrl");
  if (event.altKey) parts.push("Alt");
  if (event.shiftKey) parts.push("Shift");
  if (event.metaKey) parts.push("Win");
  if (parts.length === 0) {
    return { accelerator: null, error: "请至少按住一个修饰键（Ctrl / Alt / Shift / Win）" };
  }
  return { accelerator: `${parts.join("+")}+${key}`, error: null };
}

function keyName(code: string): string | null {
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (/^Numpad[0-9]$/.test(code)) return `NumPad${code.slice(6)}`;
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) return code;
  return CODE_NAMES[code] ?? null;
}

interface Props {
  value: string;
  onChange: (value: string) => void;
  /** Two-line layout inside a settings row: the button sits on the first line
   * and the key hint on the second, so the field beside it keeps its width. */
  compact?: boolean;
}

/** Read-only recorder field: focus it and press the wanted combination. */
export function HotkeyRecorder({ value, onChange, compact = false }: Props) {
  const [recording, setRecording] = useState(false);
  const [hint, setHint] = useState<string | null>(null);

  return (
    <div className={compact ? "hotkey-recorder is-compact" : "hotkey-recorder"}>
      <button
        type="button"
        className={recording ? "button recording" : "button"}
        onClick={() => {
          setRecording((r) => !r);
          setHint(null);
        }}
        onBlur={() => {
          setRecording(false);
          setHint(null);
        }}
        onKeyDown={(event) => {
          if (!recording) return;
          event.preventDefault();
          event.stopPropagation();
          if (event.key === "Escape") {
            setRecording(false);
            return;
          }
          const { accelerator, error } = acceleratorFromEvent({
            code: event.code,
            ctrlKey: event.ctrlKey,
            altKey: event.altKey,
            shiftKey: event.shiftKey,
            metaKey: event.metaKey,
          });
          if (error) {
            setHint(error);
            return;
          }
          if (accelerator) {
            onChange(accelerator);
            setRecording(false);
            setHint(null);
          }
        }}
      >
        {recording ? "请按下组合键…（Esc 取消）" : "按下录制"}
      </button>
      {hint && (
        <span className="error hint-inline" role="alert">
          {hint}
        </span>
      )}
      {!recording && !hint && <span className="hint">也可以直接在下方输入框里写</span>}
      <span className="visually-hidden">{value}</span>
    </div>
  );
}
