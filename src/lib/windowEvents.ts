import { useEffect, type MutableRefObject } from "react";
import { api } from "./api";
import { isComposing } from "./dom";
import {
  onAutostartChanged,
  onConfigChanged,
  onEntriesImported,
  onHidden,
  onHotkeyWarning,
  onOpenHistory,
  onOpenNotes,
  onOpenSkills,
  onShown,
} from "./events";
import type { ClipFilter } from "./clips";
import { DEFAULT_SKILL_GROUP } from "./skills";
import type { LauncherConfig, View } from "./types";

/** How long after a click the window still counts as "interacting". */
const INTERACTION_TAIL_MS = 500;

/** A click inside the window can hand the OS foreground to the WebView2 child
 * window or a focus-stealing helper for a moment. Tell the backend that the
 * user is interacting so that never counts as "switched to another app". */
export function usePointerInteraction() {
  useEffect(() => {
    let tail: number | undefined;
    let active = false;

    const set = (next: boolean) => {
      if (next === active) return;
      active = next;
      api.setInteracting(next).catch(() => undefined);
    };
    const begin = () => {
      window.clearTimeout(tail);
      set(true);
    };
    const end = () => {
      window.clearTimeout(tail);
      tail = window.setTimeout(() => set(false), INTERACTION_TAIL_MS);
    };

    window.addEventListener("pointerdown", begin, true);
    window.addEventListener("pointerup", end, true);
    window.addEventListener("pointercancel", end, true);
    return () => {
      window.clearTimeout(tail);
      set(false);
      window.removeEventListener("pointerdown", begin, true);
      window.removeEventListener("pointerup", end, true);
      window.removeEventListener("pointercancel", end, true);
    };
  }, []);
}

/** Escape decays one layer at a time: overlay, action menu, sub-view, then the
 * window itself. It is a window-level listener rather than a React one so it
 * still fires when focus sits on <body>: React only sees events inside `.frame`,
 * and opening a panel from the header leaves focus on <body> once the pressed
 * button unmounts. */
export function useEscapeToHide({
  overlayOpen,
  actionMenuOpen,
  view,
  composingRef,
  onCloseOverlay,
  onCloseActionMenu,
  onBackToSearch,
}: {
  overlayOpen: boolean;
  actionMenuOpen: boolean;
  view: View;
  composingRef: MutableRefObject<boolean>;
  onCloseOverlay: () => void;
  onCloseActionMenu: () => void;
  onBackToSearch: () => void;
}) {
  useEffect(() => {
    const onEscape = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented || isComposing(event) || composingRef.current) return;
      event.preventDefault();
      if (overlayOpen) onCloseOverlay();
      else if (actionMenuOpen) onCloseActionMenu();
      // Sub-views are reached by typing; Esc steps back to the launch view
      // before the next Esc hides the window.
      else if (view !== "search") onBackToSearch();
      else void api.hideWindow();
    };
    window.addEventListener("keydown", onEscape);
    return () => window.removeEventListener("keydown", onEscape);
  }, [overlayOpen, actionMenuOpen, composingRef, view, onCloseOverlay, onCloseActionMenu, onBackToSearch]);
}

/** Tray / second-instance requests that switch an already-open window to a view. */
export function useOpenViewEvents({
  openHistory,
  openNotes,
  openSkills,
}: {
  openHistory: () => void;
  openNotes: () => void;
  openSkills: () => void;
}) {
  useEffect(() => {
    const dispose = onOpenHistory(() => openHistory());
    return () => {
      void dispose.then((off) => off());
    };
  }, [openHistory]);

  useEffect(() => {
    const dispose = onOpenNotes(() => openNotes());
    return () => {
      void dispose.then((off) => off());
    };
  }, [openNotes]);

  useEffect(() => {
    const dispose = onOpenSkills(() => openSkills());
    return () => {
      void dispose.then((off) => off());
    };
  }, [openSkills]);
}

export interface ShowHideEvents {
  focusInput: () => void;
  readNotes: () => void | Promise<void>;
  readSkills: (force?: boolean) => void | Promise<void>;
  invalidateFileSearch: () => void;
  setPanel: (panel: { type: "none" }) => void;
  setFeedback: (value: null) => void;
  setClipFeedback: (value: null) => void;
  setActionMenu: (value: null) => void;
  setOverlay: (value: null) => void;
  setQuery: (value: string) => void;
  setActiveIndex: (value: number) => void;
  setClipActiveState: (value: number) => void;
  setClipFilter: (filter: ClipFilter) => void;
  setSkillGroup: (group: string | null) => void;
  setShowPassiveSkills: (show: boolean) => void;
  setSkillPath: (path: string | null) => void;
  setShowGeneration: (generation: number | null) => void;
  setView: (view: View) => void;
  setPinned: (value: boolean) => void;
}

/** Each summon resets the launcher to a clean state; hiding clears transient UI
 * and ends the one-showing pin. */
export function useShowHideEvents(ctx: ShowHideEvents) {
  const { focusInput, readNotes, readSkills, invalidateFileSearch } = ctx;
  useEffect(() => {
    const dispose = onShown(({ mode, generation }) => {
      invalidateFileSearch();
      ctx.setPanel({ type: "none" });
      ctx.setFeedback(null);
      ctx.setClipFeedback(null);
      ctx.setActionMenu(null);
      ctx.setOverlay(null);
      ctx.setQuery("");
      ctx.setActiveIndex(0);
      ctx.setClipActiveState(0);
      ctx.setClipFilter("all");
      ctx.setSkillGroup(DEFAULT_SKILL_GROUP);
      ctx.setShowPassiveSkills(false);
      ctx.setSkillPath(null);
      ctx.setShowGeneration(generation);
      ctx.setView(mode);
      void readNotes();
      if (mode === "skills") void readSkills();
      requestAnimationFrame(focusInput);
    });
    return () => {
      void dispose.then((off) => off());
    };
  }, [focusInput, readNotes, readSkills, invalidateFileSearch]);

  useEffect(() => {
    const dispose = onHidden(() => {
      // The native window is already hidden; cancel its debounce before React commits.
      invalidateFileSearch();
      ctx.setShowGeneration(null);
      ctx.setFeedback(null);
      ctx.setClipFeedback(null);
      ctx.setActionMenu(null);
      ctx.setOverlay(null);
      ctx.setQuery("");
      ctx.setActiveIndex(0);
      ctx.setView("search");
      // Pinning lasts for one showing: the next summon starts unpinned.
      ctx.setPinned(false);
    });
    return () => {
      void dispose.then((off) => off());
    };
  }, [invalidateFileSearch]);
}

/** Backend-pushed config replaces the UI snapshot. */
export function useConfigChanged(onConfig: (config: LauncherConfig) => void) {
  useEffect(() => {
    const dispose = onConfigChanged((next) => onConfig(next));
    return () => {
      void dispose.then((off) => off());
    };
  }, [onConfig]);
}

export function useAutostartChanged(setAutostart: (enabled: boolean) => void) {
  useEffect(() => {
    const dispose = onAutostartChanged((enabled) => setAutostart(enabled));
    return () => {
      void dispose.then((off) => off());
    };
  }, [setAutostart]);
}

/** Background system scan finished; reload the entry list. */
export function useEntriesImported(onImported: () => void) {
  useEffect(() => {
    const dispose = onEntriesImported(() => onImported());
    return () => {
      void dispose.then((off) => off());
    };
  }, [onImported]);
}

export function useHotkeyWarningEvent(setWarning: (message: string | null) => void) {
  useEffect(() => {
    const dispose = onHotkeyWarning((message) => {
      if (message) setWarning(message);
    });
    return () => {
      void dispose.then((off) => off());
    };
  }, [setWarning]);
}

/** The skills board needs a taller window than the one-line search list. The
 * window is not user-resizable, so the view decides the height. */
export function useViewHeight(view: View, generation: number | null) {
  useEffect(() => {
    if (generation !== null) void api.setViewHeight(view, generation);
  }, [view, generation]);
}

/** Keeps the blur guard in sync so focus loss never drops unsaved edits. */
export function useBlurGuard(open: boolean) {
  useEffect(() => {
    void api.setPanelOpen(open);
  }, [open]);
}
