import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { ClipboardSnapshot, LauncherConfig, NoteItem, ShowMode } from "./types";

/** Milliseconds between the window being shown and this UI becoming interactive. */
export function bootTiming() {
  const now = performance.now();
  invoke("log_event", {
    message: "ui ready",
    fields: { msSinceWindowShow: Math.round(now) },
  }).catch(() => undefined);
}

/** Fires each time the window is shown, with what it should open. */
export function onShown(handler: (shown: { mode: ShowMode; generation: number }) => void): Promise<() => void> {
  return listen<{ mode: ShowMode; generation: number }>("launcher://shown", (event) => handler(event.payload));
}

export function onClipboardChanged(handler: (snapshot: ClipboardSnapshot) => void): Promise<() => void> {
  return listen<ClipboardSnapshot>("launcher://clipboard-snapshot", (event) => handler(event.payload));
}

/** Fires whenever a note was created, edited or deleted, with the new list. */
export function onNotesChanged(handler: (notes: NoteItem[]) => void): Promise<() => void> {
  return listen<NoteItem[]>("launcher://notes", (event) => handler(event.payload ?? []));
}

/** The window is already visible; switch it to the clipboard history. */
export function onOpenHistory(handler: () => void): Promise<() => void> {
  return listen("launcher://open-history", () => handler());
}

/** The window is already visible; switch it to the skills cheat sheet. */
export function onOpenSkills(handler: () => void): Promise<() => void> {
  return listen("launcher://open-skills", () => handler());
}

/** The window is already visible; switch it to the notes. */
export function onOpenNotes(handler: () => void): Promise<() => void> {
  return listen("launcher://open-notes", () => handler());
}

export function onHidden(handler: () => void): Promise<() => void> {
  return listen("launcher://hidden", () => handler());
}

export function onConfigChanged(handler: (config: LauncherConfig) => void): Promise<() => void> {
  return listen<LauncherConfig>("launcher://config-changed", (event) => handler(event.payload));
}

export function onEntriesImported(handler: (count: number) => void): Promise<() => void> {
  return listen<number>("launcher://entries-imported", (event) => handler(event.payload));
}

export function onHotkeyWarning(handler: (message: string) => void): Promise<() => void> {
  return listen<string>("launcher://hotkey-warning", (event) => handler(event.payload));
}

export function onAutostartChanged(handler: (enabled: boolean) => void): Promise<() => void> {
  return listen<boolean>("launcher://autostart", (event) => handler(event.payload));
}
