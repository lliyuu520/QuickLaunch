import type { KeyboardEvent as ReactKeyboardEvent } from "react";
import type { ActionItem, ClipItem, LauncherEntry, NoteItem, SkillItem, View } from "./types";
import type { ClipFilter } from "./clips";
import type { ListRow } from "./commands";
import { isComposing } from "./dom";
import { dockShortcut } from "./dock";
import { isListDelete } from "./notes";

const RESULT_PAGE_STEP = 7; // Approximate visible rows below the pinned dock.
const FILTER_ORDER: ClipFilter[] = ["all", "text", "image", "pinned"];

type NumberUpdate = number | ((prev: number) => number);

export interface ActionMenuState {
  items: ActionItem[];
  index: number;
}

export interface ActionMenuKeyContext {
  menu: ActionMenuState | null;
  setMenu: (menu: ActionMenuState | null) => void;
  runAction: (action: ActionItem) => void | Promise<void>;
}

export interface SkillKeyContext {
  visibleSkills: SkillItem[];
  skillActive: number;
  setSkillPath: (path: string | null) => void;
  cycleView: (direction: 1 | -1) => void;
  copySkill: (skill: SkillItem) => void | Promise<void>;
  pasteSkill: (skill: SkillItem) => void | Promise<void>;
}

export interface ClipKeyContext {
  filteredClips: ClipItem[];
  clipActive: number;
  setClipActive: (value: NumberUpdate) => void;
  setClipFilter: (filter: ClipFilter) => void;
  cycleView: (direction: 1 | -1) => void;
  pasteOnEnter: boolean;
  query: string;
  copyClip: (item: ClipItem) => void | Promise<void>;
  pasteClip: (item: ClipItem) => void | Promise<void>;
  deleteClip: (item: ClipItem) => void | Promise<void>;
  togglePin: (item: ClipItem) => void | Promise<void>;
  saveClipAsNote: (item: ClipItem) => void | Promise<void>;
  openClipOverlay: (item: ClipItem) => void;
}

export interface NoteKeyContext {
  filteredNotes: NoteItem[];
  noteActive: number;
  setNoteActive: (value: NumberUpdate) => void;
  cycleView: (direction: 1 | -1) => void;
  query: string;
  copyNote: (id: string) => void | Promise<void>;
  pasteNote: (id: string) => void | Promise<void>;
  deleteNote: (note: NoteItem) => void | Promise<void>;
  toggleNotePin: (note: NoteItem) => void | Promise<void>;
  openNoteFromList: (note: NoteItem) => void;
  openNoteEditor: (note: NoteItem | null) => void;
}

export interface LauncherKeyContext {
  composing: boolean;
  overlayOpen: boolean;
  actionMenuOpen: boolean;
  onActionMenuKey: (event: ReactKeyboardEvent) => boolean;
  panelOpen: boolean;
  view: View;
  query: string;
  editable: boolean;
  docked: LauncherEntry[];
  activate: (entry: LauncherEntry) => void | Promise<void>;
  rows: ListRow[];
  notesOpen: boolean;
  onNoteKeyDown: (event: ReactKeyboardEvent) => void;
  historyOpen: boolean;
  onClipKeyDown: (event: ReactKeyboardEvent) => void;
  skillsOpen: boolean;
  onSkillKeyDown: (event: ReactKeyboardEvent) => void;
  openActionMenu: () => void;
  cycleView: (direction: 1 | -1) => void;
  noteMode: boolean;
  visibleNotes: NoteItem[];
  noteActive: number;
  setNoteActive: (value: NumberUpdate) => void;
  activeIndex: number;
  setActiveIndex: (value: NumberUpdate) => void;
  prefix: { kind: "note" | "skill" | "clip"; text: string } | null;
  setView: (view: View) => void;
  setClipFilter: (filter: ClipFilter) => void;
  setClipActiveState: (value: NumberUpdate) => void;
  setQuery: (query: string) => void;
  filteredNotes: NoteItem[];
  pasteNote: (id: string) => void | Promise<void>;
  openNoteEditor: (note: NoteItem | null) => void;
  captureNote: (text: string) => void | Promise<void>;
  activateRow: (row: ListRow) => void;
  toggleNotePin: (note: NoteItem) => void | Promise<void>;
  toggleEntryPin: (entry: LauncherEntry) => void | Promise<void>;
}

/** Action menu keys (the Ctrl+K menu sits above whichever view is open). */
export function handleActionMenuKey(event: ReactKeyboardEvent, ctx: ActionMenuKeyContext): boolean {
  if (!ctx.menu) return false;
  const { items, index } = ctx.menu;
  switch (event.key) {
    case "ArrowDown":
      event.preventDefault();
      ctx.setMenu({ items, index: (index + 1) % items.length });
      return true;
    case "ArrowUp":
      event.preventDefault();
      ctx.setMenu({ items, index: (index - 1 + items.length) % items.length });
      return true;
    case "Enter":
      event.preventDefault();
      void ctx.runAction(items[index]);
      return true;
    case "Escape":
      event.preventDefault();
      ctx.setMenu(null);
      return true;
    case "Ctrl+k":
      return true;
    default:
      return false;
  }
}

/** Skills sheet keys: ↑↓ move, Enter copies `/name`, Ctrl+Enter pastes,
 * Alt+1..9 pastes one of the first nine visible items, Tab cycles the views. */
export function handleSkillKeyDown(event: ReactKeyboardEvent, ctx: SkillKeyContext): void {
  const { visibleSkills, skillActive, setSkillPath, cycleView, copySkill, pasteSkill } = ctx;
  const active = visibleSkills[skillActive];
  const ctrl = event.ctrlKey || event.metaKey;
  if (event.altKey && !ctrl && /^[1-9]$/.test(event.key)) {
    const picked = visibleSkills[Number(event.key) - 1];
    if (picked) {
      event.preventDefault();
      if (event.shiftKey) void copySkill(picked);
      else void pasteSkill(picked);
    }
    return;
  }
  switch (event.key) {
    case "Tab":
      event.preventDefault();
      cycleView(event.shiftKey ? -1 : 1);
      break;
    case "ArrowDown":
      event.preventDefault();
      if (visibleSkills.length) setSkillPath(visibleSkills[(skillActive + 1) % visibleSkills.length].path);
      break;
    case "ArrowUp":
      event.preventDefault();
      if (visibleSkills.length) setSkillPath(visibleSkills[(skillActive - 1 + visibleSkills.length) % visibleSkills.length].path);
      break;
    case "Enter":
      if (!active) break;
      event.preventDefault();
      if (ctrl) void pasteSkill(active);
      else void copySkill(active);
      break;
  }
}

/** Clipboard history keys: ↑↓ move, Enter pastes or copies, Ctrl+C copies,
 * Ctrl+P pins, Delete removes, Ctrl+1..4 switch the type filter. */
export function handleClipKeyDown(event: ReactKeyboardEvent, ctx: ClipKeyContext): void {
  const {
    filteredClips, clipActive, setClipActive, setClipFilter, cycleView, pasteOnEnter,
    query, copyClip, pasteClip, deleteClip, togglePin, saveClipAsNote, openClipOverlay,
  } = ctx;
  const active = filteredClips[clipActive];
  const ctrl = event.ctrlKey || event.metaKey;
  if (ctrl && /^[1-4]$/.test(event.key)) {
    event.preventDefault();
    setClipFilter(FILTER_ORDER[Number(event.key) - 1]);
    return;
  }
  switch (event.key) {
    case "Tab":
      event.preventDefault();
      cycleView(event.shiftKey ? -1 : 1);
      break;
    case "ArrowDown":
      event.preventDefault();
      if (filteredClips.length) setClipActive((i) => (i + 1) % filteredClips.length);
      break;
    case "ArrowUp":
      event.preventDefault();
      if (filteredClips.length) setClipActive((i) => (i - 1 + filteredClips.length) % filteredClips.length);
      break;
    case "PageDown":
      event.preventDefault();
      setClipActive((i) => Math.min(filteredClips.length - 1, i + 6));
      break;
    case "PageUp":
      event.preventDefault();
      setClipActive((i) => Math.max(0, i - 6));
      break;
    case "Home":
      if (event.ctrlKey) {
        event.preventDefault();
        setClipActive(0);
      }
      break;
    case "Enter":
      if (!active) break;
      event.preventDefault();
      if (pasteOnEnter) {
        void pasteClip(active);
      } else {
        // Ctrl+Enter always pastes, whatever the default is.
        if (ctrl) void pasteClip(active);
        else void copyClip(active);
      }
      break;
    case "Delete":
      if (active && isListDelete(query, event)) {
        event.preventDefault();
        void deleteClip(active);
      }
      break;
    case " ":
      if (active) {
        event.preventDefault();
        openClipOverlay(active);
      }
      break;
    default:
      if (ctrl && event.key.toLowerCase() === "c" && active) {
        event.preventDefault();
        void copyClip(active);
      } else if (ctrl && event.key.toLowerCase() === "p" && active) {
        event.preventDefault();
        void togglePin(active);
      } else if (ctrl && event.key.toLowerCase() === "n" && active) {
        event.preventDefault();
        void saveClipAsNote(active);
      }
      break;
  }
}

/** Notes keys: ↑↓ move, Enter pastes, Ctrl+Enter copies, E edits,
 * Space opens the preview, Ctrl+P pins, Delete removes. */
export function handleNoteKeyDown(event: ReactKeyboardEvent, ctx: NoteKeyContext): void {
  const {
    filteredNotes, noteActive, setNoteActive, cycleView, query,
    copyNote, pasteNote, deleteNote, toggleNotePin, openNoteFromList, openNoteEditor,
  } = ctx;
  const active = filteredNotes[noteActive];
  const ctrl = event.ctrlKey || event.metaKey;
  switch (event.key) {
    case "Tab":
      event.preventDefault();
      cycleView(event.shiftKey ? -1 : 1);
      break;
    case "ArrowDown":
      event.preventDefault();
      if (filteredNotes.length) setNoteActive((i) => (i + 1) % filteredNotes.length);
      break;
    case "ArrowUp":
      event.preventDefault();
      if (filteredNotes.length) setNoteActive((i) => (i - 1 + filteredNotes.length) % filteredNotes.length);
      break;
    case "Enter":
      if (!active) break;
      event.preventDefault();
      if (ctrl) void copyNote(active.id);
      else void pasteNote(active.id);
      break;
    case "Delete":
      if (active && isListDelete(query, event)) {
        event.preventDefault();
        void deleteNote(active);
      }
      break;
    case " ":
      if (active) {
        event.preventDefault();
        openNoteFromList(active);
      }
      break;
    default:
      if (ctrl && event.key.toLowerCase() === "n") {
        event.preventDefault();
        openNoteEditor(null);
      } else if (ctrl && event.key.toLowerCase() === "p" && active) {
        event.preventDefault();
        void toggleNotePin(active);
      } else if (event.key.toLowerCase() === "e" && active) {
        event.preventDefault();
        openNoteEditor(active);
      }
      break;
  }
}

/** The launcher's root key handler: overlays/menus/panels first, then the
 * current view's handler, then launch-view keys (dock shortcuts, Ctrl+K,
 * navigation, Enter, Ctrl+N/P). */
export function handleLauncherKeyDown(event: ReactKeyboardEvent, ctx: LauncherKeyContext): void {
  const {
    composing, overlayOpen, actionMenuOpen, onActionMenuKey, panelOpen,
    view, query, editable, docked, activate, rows,
    notesOpen, onNoteKeyDown, historyOpen, onClipKeyDown, skillsOpen, onSkillKeyDown,
    openActionMenu, cycleView, noteMode, visibleNotes, noteActive, setNoteActive, activeIndex, setActiveIndex,
    prefix, setView, setClipFilter, setClipActiveState, setQuery, filteredNotes,
    pasteNote, openNoteEditor, captureNote, activateRow, toggleNotePin, toggleEntryPin,
  } = ctx;
  // Escape is handled by a window-level listener (`useEscapeToHide`), not here:
  // focus drops to <body> whenever the focused button is unmounted (opening
  // settings from the header does exactly that), and events on <body> never
  // reach this React handler bound to `.frame`.
  // While an IME is composing, Enter/arrows belong to the candidate window.
  if (isComposing(event) || composing) return;
  // The overlay owns its own keys from here on.
  if (overlayOpen) return;
  // The action menu sits above whichever view is open.
  if (actionMenuOpen && onActionMenuKey(event)) return;
  // The panels handle their own keys from here on.
  if (panelOpen) return;

  if (view === "search" && !query.trim() && !actionMenuOpen && editable) {
    const entry = dockShortcut(docked, event);
    if (entry) {
      event.preventDefault();
      void activate(entry);
      return;
    }
  }

  const ctrl = event.ctrlKey || event.metaKey;
  // Ctrl+K / "→" on a selected row: the same secondary actions everywhere.
  // With a single unqueried row "→" belongs to the textbox (move the caret).
  const arrowOpensMenu = event.key === "ArrowRight" && !query && rows.length > 1;
  if ((ctrl && event.key.toLowerCase() === "k") || arrowOpensMenu) {
    event.preventDefault();
    openActionMenu();
    return;
  }

  if (notesOpen) {
    onNoteKeyDown(event);
    return;
  }
  if (historyOpen) {
    onClipKeyDown(event);
    return;
  }
  if (skillsOpen) {
    onSkillKeyDown(event);
    return;
  }

  switch (event.key) {
    case "Tab":
      // Tab cycles 启动 → 剪贴板 → 便签; Shift+Tab goes back. The focus never
      // leaves the input.
      event.preventDefault();
      cycleView(event.shiftKey ? -1 : 1);
      break;
    case "ArrowDown":
      event.preventDefault();
      if (noteMode) {
        if (visibleNotes.length) setNoteActive((i) => (i + 1) % visibleNotes.length);
      } else if (rows.length) setActiveIndex((i) => (i + 1) % rows.length);
      break;
    case "ArrowUp":
      event.preventDefault();
      if (noteMode) {
        if (visibleNotes.length) setNoteActive((i) => (i - 1 + visibleNotes.length) % visibleNotes.length);
      } else if (rows.length) setActiveIndex((i) => (i - 1 + rows.length) % rows.length);
      break;
    case "PageDown":
      event.preventDefault();
      if (!noteMode && rows.length) setActiveIndex((i) => Math.min(rows.length - 1, i + RESULT_PAGE_STEP));
      break;
    case "PageUp":
      event.preventDefault();
      if (!noteMode && rows.length) setActiveIndex((i) => Math.max(0, i - RESULT_PAGE_STEP));
      break;
    case "Enter": {
      event.preventDefault();
      if (prefix?.kind === "clip") {
        // "c <text>": jump into the clipboard with that search.
        setView("history");
        setClipFilter("all");
        setClipActiveState(0);
        setQuery(prefix.text);
        break;
      }
      if (prefix?.kind === "note") {
        if (prefix.text.trim()) {
          void captureNote(prefix.text.trim());
          break;
        }
      }
      if (noteMode) {
        const activeNote = filteredNotes[noteActive];
        // With nothing listed ("n " alone), Enter opens a new note.
        if (activeNote) void pasteNote(activeNote.id);
        else openNoteEditor(null);
        break;
      }
      const target = rows[activeIndex];
      if (target) activateRow(target);
      break;
    }
    default:
      if (ctrl && event.key.toLowerCase() === "n" && !noteMode) {
        event.preventDefault();
        openNoteEditor(null);
      } else if (ctrl && event.key.toLowerCase() === "p") {
        const activeNote = noteMode ? visibleNotes[noteActive] : undefined;
        if (activeNote) {
          event.preventDefault();
          void toggleNotePin(activeNote);
          break;
        }
        // Search page: Ctrl+P pins the selected program above the usage order.
        const activeRow = rows[activeIndex];
        if (activeRow?.type === "entry") {
          event.preventDefault();
          void toggleEntryPin(activeRow.entry);
        }
      }
      break;
  }
}
