/** Tauri invokes reject with the plain error string, so most failures are
 * already readable. Encoding it here avoids the console warning Tauri logs for
 * every string rejection ("This is not an Error instance") and gives callers a
 * stable `Error` shape. */
export function toError(error: unknown): Error {
  return error instanceof Error ? error : new Error(String(error));
}

/** Human text for a rejected promise.
 *
 * `String(error)` is only safe for those IPC strings: anything else (a
 * synthetic `Event` from a handler that received the bubbling event instead of
 * its argument, a DOM event wrapper) stringifies to `[object Object]` or to a
 * circular-structure TypeError and hides the real message, so those fall back to
 * their `message` and finally to a neutral text.
 */
export function errorText(error: unknown): string {
  if (typeof error === "string") return error || "操作失败";
  if (error instanceof Error) return error.message || "操作失败";
  if (error && typeof error === "object") {
    const message = (error as { message?: unknown }).message;
    if (typeof message === "string" && message) return message;
    const type = (error as { type?: unknown }).type;
    // Bubbled DOM event: name the event instead of `[object Object]`.
    if (typeof type === "string" && type) return `操作失败（事件：${type}）`;
  }
  return "操作失败";
}

if (import.meta.vitest) {
  const { describe, it, expect } = import.meta.vitest;

  describe("errorText", () => {
    it("passes IPC strings through", () => {
      expect(errorText("便签不存在")).toBe("便签不存在");
      expect(errorText("")).toBe("操作失败");
    });

    it("uses the message of an Error", () => {
      expect(errorText(new TypeError("Converting circular structure to JSON"))).toBe(
        "Converting circular structure to JSON",
      );
    });

    it("never stringifies DOM events or circular objects", () => {
      const event = { type: "click", target: {} };
      (event as { self?: unknown }).self = event;
      expect(errorText(event)).toBe("操作失败（事件：click）");
      const circular: Record<string, unknown> = {};
      circular.self = circular;
      expect(errorText(circular)).toBe("操作失败");
      expect(errorText(undefined)).toBe("操作失败");
    });
  });

  describe("toError", () => {
    it("wraps IPC strings and keeps real errors", () => {
      expect(toError("便签不存在").message).toBe("便签不存在");
      const original = new TypeError("boom");
      expect(toError(original)).toBe(original);
    });
  });
}
