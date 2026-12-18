import { useEffect } from "react";
import type { Feedback } from "./types";

/** How long a "done" note stays up before it fades out on its own. */
export const FEEDBACK_OK_MS = 2600;
/** Errors keep the message readable for longer; some are worth re-reading. */
export const FEEDBACK_ERROR_MS = 6000;

/** Clears a success/error notice after its reading time. */
export function useTransientFeedback(feedback: Feedback | null, clear: (value: null) => void) {
  useEffect(() => {
    if (!feedback) return;
    const timer = window.setTimeout(() => clear(null), feedback.kind === "error" ? FEEDBACK_ERROR_MS : FEEDBACK_OK_MS);
    return () => window.clearTimeout(timer);
  }, [feedback, clear]);
}
