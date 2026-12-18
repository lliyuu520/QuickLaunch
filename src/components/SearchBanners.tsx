import type { Feedback } from "../lib/types";
import { cx } from "../lib/dom";

interface Props {
  configError: string | null;
  startFresh: boolean;
  onResetConfig: () => void;
  warnings: string[];
  hotkeyWarning: string | null;
  onOpenShortcuts: () => void;
  /** Trimmed text typed after "n "; shown as a capture hint. */
  notePrefixText: string;
  feedback: Feedback | null;
  /** Seconds left of the user's privacy pause (0: not paused). */
  privacyPause: number;
  onResumeRecording: () => void;
  clipFeedback: Feedback | null;
}

/** Notices stacked above the list: config, warnings, hotkey, capture preview,
 * feedback and the clipboard privacy-pause countdown. */
export function SearchBanners({
  configError,
  startFresh,
  onResetConfig,
  warnings,
  hotkeyWarning,
  onOpenShortcuts,
  notePrefixText,
  feedback,
  privacyPause,
  onResumeRecording,
  clipFeedback,
}: Props) {
  return (
    <>
      {configError && (
        <div className="error banner" role="alert">
          <span>{configError}</span>
          {startFresh ? (
            <span className="banner-action">原文件已备份为 *.broken-*.json</span>
          ) : (
            <button type="button" className="button ghost small" onClick={onResetConfig}>
              备份后重新开始
            </button>
          )}
        </div>
      )}
      {!configError && warnings.length > 0 && (
        <p className="notice banner" role="status">
          {warnings.join("；")}
        </p>
      )}
      {hotkeyWarning && (
        <div className="notice banner warn" role="alert">
          <span>{hotkeyWarning}</span>
          <button
            type="button"
            className="button ghost small"
            onMouseDown={(e) => e.preventDefault()}
            onClick={onOpenShortcuts}
          >
            去修改
          </button>
        </div>
      )}
      {notePrefixText && (
        <p className="notice banner" role="status">
          回车记下便签：「{notePrefixText.slice(0, 60)}」
        </p>
      )}
      {feedback && (
        <p className={cx("notice banner", feedback.kind === "error" && "error")} role="alert">
          {feedback.text}
        </p>
      )}
      {privacyPause > 0 && (
        <p className="notice banner warn" role="status">
          <span>
            已暂停记录剪贴板，还有 {Math.ceil(privacyPause / 60)} 分钟自动恢复
          </span>
          <button
            type="button"
            className="button ghost small"
            onMouseDown={(e) => e.preventDefault()}
            onClick={onResumeRecording}
          >
            立即恢复
          </button>
        </p>
      )}
      {clipFeedback && (
        <p
          className={cx("notice banner", clipFeedback.kind === "error" && "error")}
          role="status"
        >
          {clipFeedback.text}
        </p>
      )}
    </>
  );
}
