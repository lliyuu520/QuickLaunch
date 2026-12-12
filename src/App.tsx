import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { api } from "./lib/api";
import { cx, isComposing } from "./lib/dom";
import {
  bootTiming,
  onAutostartChanged,
  onClipboardChanged,
  onHidden,
  onEntriesImported,
  onHotkeyChanged,
  onHotkeyWarning,
  onNotesChanged,
  onOpenHistory,
  onOpenNotes,
  onOpenSkills,
  onShown,
} from "./lib/events";
import { useComposing } from "./lib/ime";
import { useSystemTheme } from "./lib/theme";
import { search } from "./lib/search";
import type {
  ClipItem,
  ClipboardAction,
  ClipboardSettings,
  EntryActionId,
  EntryKind,
  LauncherConfig,
  LauncherEntry,
  NoteDraft,
  NoteItem,
  SearchFallback,
  ShowMode,
  SkillItem,
  SkillsView,
  SystemCommandId,
} from "./lib/types";
import { cleanText, filterClips, type ClipFilter } from "./lib/clips";
import { filterNotes, noteTitle } from "./lib/notes";
import { mergeRows, rowDomId, type ListRow, type SystemCommand } from "./lib/commands";
import { calculate, type CalcResult } from "./lib/calculator";
import { resolveQuicklink } from "./lib/quicklinks";
import { errorText } from "./lib/errors";
import { SkillsBoard, filterSkills, type SkillGroupId } from "./components/SkillsBoard";
import { EntryEditor } from "./components/EntryEditor";
import { ClipList } from "./components/ClipList";
import { NoteList } from "./components/NoteList";
import { NoteEditor } from "./components/NoteEditor";
import { Overlay, type OverlayState } from "./components/Overlay";
import { ResultList } from "./components/ResultList";
import { Settings, type SettingsTab } from "./components/Settings";
import { ManageEntries } from "./components/ManageEntries";

/** How long after a click the window still counts as "interacting". */
const INTERACTION_TAIL_MS = 500;
const RESULT_PAGE_STEP = 7; // Approximate visible rows in the 420px window.
const EMPTY_ENTRIES: LauncherEntry[] = [];

/** The three list views; Tab cycles through them. */
export type View = "search" | "history" | "notes" | "skills";

type Panel =
  | { type: "none" }
  | { type: "settings"; tab: SettingsTab }
  | { type: "manage" }
  | {
      type: "editor";
      entry: LauncherEntry | null;
      defaults?: { kind: EntryKind; target: string };
    }
  | { type: "note"; note: NoteItem | null };

interface Feedback {
  kind: "error" | "info";
  text: string;
}

/** One action offered for the selected row kill this window. */
interface ActionItem {
  id: string;
  label: string;
  hint?: string;
  danger?: boolean;
  run: () => void | Promise<void>;
}

const FILTER_ORDER: ClipFilter[] = ["all", "text", "image", "pinned"];

/** How often the history is re-read while it is on screen. The backend also
 * pushes an event on every change; the timer covers the "current" flag. */
const CLIP_POLL_MS = 2000;

/** Prefixes typed in the search box: "n " captures a note, "c " searches
 * the clipboard history. */
const NOTE_PREFIX = /^n\s(.*)$/s;
const SKILL_PREFIX = /^s\s(.*)$/s;
const CLIP_PREFIX = /^c\s(.*)$/s;

/** True when both image maps hold the same ids and data. */
function hasSameKeys(a: Record<string, string>, b: Record<string, string>): boolean {
  const keys = Object.keys(a);
  return keys.length === Object.keys(b).length && keys.every((key) => a[key] === b[key]);
}

/** Splits "s <text>" / "n <text>" / "c <text>" off the query. The skill prefix
 * is checked before the clipboard one because both start with "s". */
function matchPrefix(query: string): { kind: "note" | "skill" | "clip"; text: string } | null {
  for (const [kind, pattern] of [
    ["note", NOTE_PREFIX],
    ["skill", SKILL_PREFIX],
    ["clip", CLIP_PREFIX],
  ] as const) {
    const match = pattern.exec(query);
    if (match) return { kind, text: match[1] };
  }
  return null;
}

/** A pasted web address, opened directly instead of searched for. */
export function isWebUrl(text: string): boolean {
  return new RegExp("^https?://[^\s]+\\.\S+$", "i").test(text.trim());
}

/** An existing local file or folder path. The frontend cannot stat files, so
 * the backend checks; this only recognises the shape. */
export function isLocalPath(text: string): boolean {
  const value = text.trim().replace(/^"|"$/g, "");
  if (/\s/.test(value)) return false;
  return new RegExp("^[A-Za-z]:" + "\\" + "[\\\\/]").test(value) || value.startsWith("\\\\");
}

/** Where the window shows each view. */
function showModeView(mode: ShowMode): View {
  if (mode === "history" || mode === "notes" || mode === "skills") return mode;
  return "search";
}

export function App() {
  const [config, setConfig] = useState<LauncherConfig | null>(null);
  const [configError, setConfigError] = useState<string | null>(null);
  const [warnings, setWarnings] = useState<string[]>([]);
  const [icons, setIcons] = useState<Record<string, string | null>>({});
  const [query, setQuery] = useState("");
  const [activeIndex, setActiveIndex] = useState(0);
  const [panel, setPanel] = useState<Panel>({ type: "none" });
  const [feedback, setFeedback] = useState<Feedback | null>(null);
  // A config file that cannot be read must not be silently replaced; editing is
  // blocked until the user explicitly starts over.
  const [startFresh, setStartFresh] = useState(false);
  // A configured hotkey that could not be registered must be visible, not
  // silently ignored.
  const [hotkeyWarning, setHotkeyWarning] = useState<string | null>(null);
  const [autostart, setAutostart] = useState(false);
  // The clipboard and the notes are built-in rows; each view opens from its
  // row, the tray, its prefix or the default-view setting.
  const [view, setView] = useState<View>("search");
  const [clips, setClips] = useState<ClipItem[]>([]);
  const [clipImages, setClipImages] = useState<Record<string, string>>({});
  const [clipFilter, setClipFilter] = useState<ClipFilter>("all");
  const [clipCurrent, setClipCurrent] = useState(false);
  const [clipFeedback, setClipFeedback] = useState<Feedback | null>(null);
  const [clipActive, setClipActive] = useState(0);
  const [clipboardPath, setClipboardPath] = useState("");
  const [clipboardBroken, setClipboardBroken] = useState(false);
  // Seconds left of the user's "pause recording" (0: recording normally).
  const [privacyPause, setPrivacyPause] = useState(0);
  const [clipActions, setClipActions] = useState<ClipboardAction[]>([]);
  const [notes, setNotes] = useState<NoteItem[]>([]);
  const [noteActive, setNoteActive] = useState(0);
  const [notesPath, setNotesPath] = useState("");
  const [notesBroken, setNotesBroken] = useState(false);
  // Skills cheat sheet ("Skills 速查"): read from SKILL.md files on demand.
  const [skillsView, setSkillsView] = useState<SkillsView | null>(null);
  const [skillsLoading, setSkillsLoading] = useState(false);
  const [skillGroup, setSkillGroup] = useState<SkillGroupId>("all");
  const [skillActive, setSkillActive] = useState(0);
  // Web-search fallback (off unless the user turns it on in settings).
  const [fallback, setFallback] = useState<SearchFallback | null>(null);
  // Ctrl+K / "→" action menu over the selected row.
  const [actionMenu, setActionMenu] = useState<{ items: ActionItem[]; index: number } | null>(null);
  const [overlay, setOverlay] = useState<OverlayState | null>(null);
  const [busy, setBusy] = useState(false);
  // Portable layout from the backend ("数据" tab); null until loaded.
  const [dataInfo, setDataInfo] = useState<{
    portable: boolean;
    portableWarning: boolean;
    configDir: string;
    portableDir: string;
  } | null>(null);
  const [restarting, setRestarting] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);
  const { composing, composingRef } = useComposing();
  useSystemTheme();

  const entries = config?.entries ?? EMPTY_ENTRIES;
  const panelOpen = panel.type !== "none";
  const editable = !configError || startFresh;
  const historyOpen = view === "history" && panel.type === "none";
  const notesOpen = view === "notes" && panel.type === "none";
  const skillsOpen = view === "skills" && panel.type === "none";
  const prefix = useMemo(() => matchPrefix(query), [query]);
  // "n " browses the notes; a bare "n" still ranks the 便签 command.
  const noteMode = view === "notes" || prefix?.kind === "note";
  // "s " browses the skills sheet.
  const skillMode = prefix?.kind === "skill";
  const searchText = prefix ? prefix.text : query;
  // The calculator sees the raw text: "50%" or "0xff" must get it before
  // any prefix or URL is considered.
  const calc = useMemo(() => calculate(query), [query]);
  const quicklink = useMemo(
    () => (noteMode || skillMode || prefix ? null : resolveQuicklink(entries, query)),
    [entries, query, noteMode, skillMode, prefix],
  );
  const rows = useMemo(() => {
    if (noteMode) {
      return mergeRows(
        { entries: [], notes, allNotes: true },
        prefix ? prefix.text : "",
      ).map((r) => r.row);
    }
    if (skillMode) {
      return mergeRows(
        { entries: [], skills: skillsView?.skills ?? [], allSkills: true },
        prefix ? prefix.text : "",
      ).map((r) => r.row);
    }
    const link = quicklink
      ? { label: `在「${quicklink.entry.name}」里搜索：${quicklink.query}`, target: quicklink.target }
      : null;
    const matched = mergeRows(
      {
        entries: search(entries, searchText),
        notes,
        skills: skillsView?.skills ?? [],
        // Text copies only, at most a handful, and only once the query is
        // specific enough (two characters) to be about content.
        clips:
          searchText.trim().length >= 2
            ? clips
                .filter((item) => item.kind === "text" && !item.files)
                .slice(0, 50)
                .map((item) => ({ id: item.id, preview: (item.text ?? "").slice(0, 160), source: item.source }))
            : [],
        calc,
        quicklink: link,
      },
      searchText,
    );
    // Nothing to show and a fallback is configured: offer a web search.
    const real = matched.filter((r) => r.row.type !== "command" && r.row.type !== "system");
    if (real.length === 0 && fallback?.enabled && searchText.trim()) {
      matched.push({ row: { type: "search", query: searchText }, score: 0.05, keywordIndex: 0 });
    }
    return matched.map((r) => r.row);
  }, [entries, notes, skillsView, clips, searchText, noteMode, skillMode, prefix, calc, quicklink, fallback]);
  const filteredClips = useMemo(
    () => filterClips(clips, clipFilter, historyOpen ? query : ""),
    [clips, clipFilter, query, historyOpen],
  );
  const filteredNotes = useMemo(
    () => filterNotes(notes, notesOpen ? query : ""),
    [notes, query, notesOpen],
  );
  // Notes shown while browsing ("n " or the 便签 row) follow the active list.
  const visibleNotes = filteredNotes;
  const visibleSkills = useMemo(
    () => filterSkills(skillsView, skillGroup, skillsOpen ? query : prefix?.kind === "skill" ? prefix.text : ""),
    [skillsView, skillGroup, skillsOpen, query, prefix],
  );

  // ----- bootstrap -------------------------------------------------------
  const refresh = useCallback(async () => {
    const result = await api.loadConfig();
    setConfig(result.config);
    setConfigError(result.error);
    setWarnings(result.warnings);
    api.loadIcons().then((list) => {
      setIcons(Object.fromEntries(list.map((item) => [item.id, item.icon])));
    });
  }, []);

  const readNotes = useCallback(async () => {
    try {
      const view = await api.notesView();
      setNotes(view.notes);
      setNotesPath(view.path);
      setNotesBroken(view.broken);
    } catch {
      // The file may be locked for a moment; the next read retries.
    }
  }, []);

  const readSkills = useCallback(async (force = false) => {
    setSkillsLoading(true);
    try {
      setSkillsView(await api.skillsView(force));
    } catch {
      // A missing folder or a locked file: the sheet shows what it has.
    } finally {
      setSkillsLoading(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
    void readNotes();
    // The sheets are cheap (small files, cached in the backend); read them
    // once so "s " and the skills rows work without opening the sheet.
    void readSkills();
    api.autostartStatus().then((s) => setAutostart(s.enabled));
    api
      .searchFallback()
      .then((view) => setFallback(view.settings))
      .catch(() => undefined);
    api.dataInfo().then(setDataInfo).catch(() => undefined);
    api
      .hotkeyStatus()
      .then((status) => {
        if (!status.error) return;
        setHotkeyWarning(
          status.fallback
            ? `${status.error}。当前可用备用快捷键 ${status.fallback} 呼出，请在设置中修改。`
            : status.error,
        );
      })
      .catch(() => undefined);
    bootTiming();
  }, [refresh, readNotes]);

  // The backend imports Start Menu / desktop / Store apps in the background on
  // startup; reload once it is done so results appear without a manual scan.
  useEffect(() => {
    const dispose = onEntriesImported(() => {
      void refresh();
    });
    return () => {
      void dispose.then((off) => off());
    };
  }, [refresh]);

  useEffect(() => {
    const dispose = onHotkeyWarning((message) => {
      if (message) setHotkeyWarning(message);
    });
    return () => {
      void dispose.then((off) => off());
    };
  }, []);

  // ----- clipboard history ------------------------------------------------
  // `withImages` is only true for the history view: loading PNGs while the
  // user is only searching would waste time on the hot path. `withCurrent`
  // compares against the clipboard itself and is only worth it when the
  // window is about to show the history.
  const readClips = useCallback(async (withImages: boolean, withCurrent: boolean) => {
    try {
      const result = await api.clipboardView(withImages, withCurrent);
      setConfig((c) => (c ? { ...c, clipboard: result.settings } : c));
      setClips(result.items);
      setClipCurrent(result.current);
      setClipboardPath(result.path);
      setClipboardBroken(result.broken);
      setPrivacyPause(result.privacyRemaining);
      setClipImages((previous) =>
        withImages && !hasSameKeys(previous, result.images) ? result.images : previous,
      );
    } catch {
      // The history file may be locked for a moment; the next poll retries.
    }
  }, []);

  // The backend pushes the new list after every capture; the timer only needs
  // to run while the history is visible (it keeps the "current" flag fresh).
  useEffect(() => {
    // Once on mount as well: the window may already be visible with the
    // history as its start view before any `shown` event is listened to.
    void readClips(false, false);
    const dispose = onClipboardChanged((items) => setClips(items));
    return () => {
      void dispose.then((off) => off());
    };
  }, [readClips]);

  // The search list shows matching text copies under the launch results, so
  // read the history once on mount even if the clipboard view is never opened.
  useEffect(() => {
    void readClips(false, false);
  }, []);

  useEffect(() => {
    const dispose = onNotesChanged((items) => setNotes(items));
    return () => {
      void dispose.then((off) => off());
    };
  }, []);

  useEffect(() => {
    if (!historyOpen) return;
    const timer = window.setInterval(() => void readClips(true, true), CLIP_POLL_MS);
    return () => window.clearInterval(timer);
  }, [historyOpen, readClips]);

  useEffect(() => {
    if (clipActive >= filteredClips.length) {
      setClipActive(Math.max(0, filteredClips.length - 1));
    }
  }, [filteredClips.length, clipActive]);

  useEffect(() => {
    setClipActive(0);
  }, [clipFilter, query]);

  useEffect(() => {
    if (noteActive >= visibleNotes.length) setNoteActive(Math.max(0, visibleNotes.length - 1));
  }, [visibleNotes.length, noteActive]);

  useEffect(() => {
    setNoteActive(0);
  }, [query]);

  // Semantic actions of the selected clip ("在浏览器打开" etc.).
  const activeClip = filteredClips[clipActive];
  useEffect(() => {
    if (!historyOpen || !activeClip || activeClip.kind !== "text") {
      setClipActions([]);
      return;
    }
    let disposed = false;
    api
      .clipboardActions(activeClip.id)
      .then((list) => {
        if (!disposed) setClipActions(list);
      })
      .catch(() => {
        if (!disposed) setClipActions([]);
      });
    return () => {
      disposed = true;
    };
  }, [historyOpen, activeClip?.id, activeClip?.kind]);

  /** Puts an item back on the clipboard; the user pastes it themselves. */
  const copyClip = useCallback(
    async (item: ClipItem) => {
      setClipFeedback(null);
      try {
        await api.copyClip(item.id);
        setClipFeedback({ kind: "info", text: "已复制到剪贴板，可直接 Ctrl+V 粘贴" });
        setClipCurrent(item.id === clips[0]?.id);
        void readClips(false, false);
      } catch (error) {
        setClipFeedback({ kind: "error", text: errorText(error) });
      }
    },
    [clips, readClips],
  );

  /** Copies text with soft-wrapped lines joined. */
  const copyClean = useCallback(async (item: ClipItem) => {
    const text = cleanText(item.text ?? "");
    await navigator.clipboard?.writeText(text);
    setClipFeedback({ kind: "info", text: "已合并换行并复制" });
  }, []);

  /** Copies the item and sends Ctrl+V to the app the user came from. */
  const pasteClip = useCallback(async (item: ClipItem) => {
    setClipFeedback(null);
    try {
      // Keep the history from recording our own write while the window closes.
      void api.setClipboardPaused(true);
      await api.pasteClip(item.id);
    } catch (error) {
      setClipFeedback({ kind: "error", text: errorText(error) });
    }
  }, []);

  const togglePin = useCallback(async (item: ClipItem) => {
    setClipFeedback(null);
    try {
      setClips(await api.toggleClipPin(item.id));
      setClipFeedback({ kind: "info", text: item.pinned ? "已取消固定" : "已固定到最前面" });
    } catch (error) {
      setClipFeedback({ kind: "error", text: errorText(error) });
    }
  }, []);

  const deleteClip = useCallback(async (item: ClipItem) => {
    setClipFeedback(null);
    try {
      setClips(await api.deleteClip(item.id));
      setClipFeedback({ kind: "info", text: "已删除这条记录" });
    } catch (error) {
      setClipFeedback({ kind: "error", text: errorText(error) });
    }
  }, []);

  const saveClipAsNote = useCallback(async (item: ClipItem) => {
    setClipFeedback(null);
    try {
      const note = await api.clipToNote(item.id);
      setClipFeedback({ kind: "info", text: `已存为便签「${noteTitle(note)}」` });
    } catch (error) {
      setClipFeedback({ kind: "error", text: errorText(error) });
    }
  }, []);

  /** "隐私暂停 5 分钟": stops recording independently of the paste mute,
   * so hiding the window does not cancel it. */
  const pauseRecording = useCallback(async (paused: boolean) => {
    setClipFeedback(null);
    try {
      setPrivacyPause(await api.setClipboardPrivacyPause(paused));
      setClipFeedback({
        kind: "info",
        text: paused ? "已暂停记录剪贴板，5 分钟后自动恢复" : "已恢复记录剪贴板",
      });
    } catch (error) {
      setClipFeedback({ kind: "error", text: errorText(error) });
    }
  }, []);

  // A running pause ends on the backend's clock; the banner counts down with
  // it and disappears when it is over.
  useEffect(() => {
    if (privacyPause <= 0) return;
    const timer = window.setInterval(() => {
      setPrivacyPause((left) => {
        if (left <= 1) {
          window.clearInterval(timer);
          return 0;
        }
        return left - 1;
      });
    }, 1000);
    return () => window.clearInterval(timer);
  }, [privacyPause > 0]);

  // ----- notes ------------------------------------------------------------
  const saveNote = useCallback(async (draft: NoteDraft) => {
    const saved = await api.upsertNote(draft);
    // Keep the in-memory copy in step so the list and the editor agree.
    setNotes((list) => {
      const exists = list.some((n) => n.id === saved.id);
      const next = exists ? list.map((n) => (n.id === saved.id ? saved : n)) : [...list, saved];
      return next.sort((a, b) => (b.pinned ? 1 : 0) - (a.pinned ? 1 : 0) || b.updatedAt - a.updatedAt);
    });
    return saved;
  }, []);

  /** Returns nothing on purpose: these are used directly as click handlers. */
  const openNoteEditor = useCallback((note: NoteItem | null): void => {
    setOverlay(null);
    setActionMenu(null);
    setPanel({ type: "note", note });
    setFeedback(null);
  }, []);

  const toggleNotePin = useCallback(async (note: NoteItem) => {
    setFeedback(null);
    try {
      await api.toggleNotePin(note.id);
      setFeedback({ kind: "info", text: note.pinned ? "已取消置顶" : "已置顶" });
    } catch (error) {
      setFeedback({ kind: "error", text: errorText(error) });
    }
  }, []);

  const deleteNote = useCallback(async (note: NoteItem) => {
    setFeedback(null);
    try {
      await api.deleteNote(note.id);
      setFeedback({ kind: "info", text: `已删除便签「${noteTitle(note)}」` });
    } catch (error) {
      setFeedback({ kind: "error", text: errorText(error) });
    }
  }, []);

  const copyNote = useCallback(async (id: string) => {
    await api.copyNote(id);
    setFeedback({ kind: "info", text: "已复制便签内容（片段已展开）" });
  }, []);

  const pasteNote = useCallback(async (id: string) => {
    await api.pasteNote(id);
  }, []);

  /** Toggles a todo line and returns the saved note, so the editor can show
   * the new content right away instead of waiting for the next save. */
  const toggleNoteTodo = useCallback(async (note: NoteItem, line: number): Promise<NoteItem> => {
    const saved = await api.toggleNoteCheckbox(note.id, line);
    setOverlay((current) =>
      current && current.kind === "note" && current.id === note.id
        ? { ...current, content: saved.content }
        : current,
    );
    return saved;
  }, []);

  /** `n <text>` + Enter: store the text and tell the user. */
  const captureNote = useCallback(
    async (text: string) => {
      setFeedback(null);
      try {
        const note = await api.captureNote(text);
        setQuery("");
        setFeedback({ kind: "info", text: `已记下便签「${noteTitle(note)}」` });
      } catch (error) {
        setFeedback({ kind: "error", text: errorText(error) });
      }
    },
    [],
  );

  // ----- focus management -------------------------------------------------
  const focusInput = useCallback(() => {
    const input = inputRef.current;
    if (!input) return;
    input.focus();
    input.setSelectionRange(input.value.length, input.value.length);
  }, []);

  // Each show resets the launcher to a clean state and focuses the input.
  useEffect(() => {
    const dispose = onShown((mode) => {
      setPanel({ type: "none" });
      setFeedback(null);
      setClipFeedback(null);
      setActionMenu(null);
      setOverlay(null);
      setQuery("");
      setActiveIndex(0);
      setClipActive(0);
      setClipFilter("all");
      setView(showModeView(mode));
      void readClips(mode === "history", mode === "history");
      void readNotes();
      if (mode === "skills") void readSkills();
      requestAnimationFrame(focusInput);
    });
    return () => {
      void dispose.then((off) => off());
    };
  }, [focusInput, readClips, readNotes]);

  // Keep the blur-guard in sync so focus loss never drops unsaved edits.
  // An open note editor protects its draft; the action menu, overlay and the
  // notes list get the same protection because they are part of the task.
  useEffect(() => {
    void api.setPanelOpen(panelOpen || actionMenu !== null || overlay !== null || notesOpen);
  }, [panelOpen, actionMenu, overlay, notesOpen]);

  useEffect(() => {
    const dispose = onHidden(() => {
      setFeedback(null);
      setClipFeedback(null);
      setActionMenu(null);
      setOverlay(null);
      setQuery("");
      setActiveIndex(0);
      setView("search");
    });
    return () => {
      void dispose.then((off) => off());
    };
  }, []);

  useEffect(() => {
    const dispose = onHotkeyChanged((hotkey) => {
      setConfig((c) => (c ? { ...c, hotkey } : c));
    });
    return () => {
      void dispose.then((off) => off());
    };
  }, []);

  useEffect(() => {
    const dispose = onAutostartChanged(setAutostart);
    return () => {
      void dispose.then((off) => off());
    };
  }, []);

  // A click inside the window can hand the OS foreground to the WebView2 child
  // window or a focus-stealing helper for a moment. Tell the backend that the
  // user is interacting so that never counts as "switched to another app".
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

  useEffect(() => {
    setActiveIndex(0);
  }, [query]);

  useEffect(() => {
    if (activeIndex >= rows.length) setActiveIndex(Math.max(0, rows.length - 1));
  }, [rows.length, activeIndex]);

  // ----- actions ----------------------------------------------------------
  const activate = useCallback(
    async (entry: LauncherEntry) => {
      setFeedback(null);
      try {
        await api.launchEntry(entry.id);
        // The backend hides the window on success; reflect the usage locally.
        setConfig((c) =>
          c
            ? {
                ...c,
                entries: c.entries.map((e) =>
                  e.id === entry.id
                    ? { ...e, useCount: e.useCount + 1, lastUsedAt: Date.now() }
                    : e,
                ),
              }
            : c,
        );
      } catch (error) {
        setFeedback({ kind: "error", text: errorText(error) });
      }
    },
    [],
  );

  const persist = useCallback(
    async (next: LauncherConfig) => {
      const saved = await api.saveConfig(next);
      setConfig(saved);
      setConfigError(null);
      setStartFresh(false);
      return saved;
    },
    [],
  );

  const saveEntry = useCallback(
    async (entry: LauncherEntry) => {
      if (!config) throw new Error("配置尚未加载");
      const exists = config.entries.some((e) => e.id === entry.id);
      const nextEntries = exists
        ? config.entries.map((e) => (e.id === entry.id ? entry : e))
        : [...config.entries, entry];
      await persist({ ...config, entries: nextEntries });
      setPanel({ type: "manage" });
      setFeedback({ kind: "info", text: exists ? "已保存修改" : "已添加入口" });
      api.loadIcons().then((list) => {
        setIcons(Object.fromEntries(list.map((item) => [item.id, item.icon])));
      });
    },
    [config, persist],
  );

  const deleteEntry = useCallback(
    async (entry: LauncherEntry) => {
      if (!config) throw new Error("配置尚未加载");
      await persist({ ...config, entries: config.entries.filter((e) => e.id !== entry.id) });
      setFeedback({ kind: "info", text: `已删除「${entry.name}」` });
    },
    [config, persist],
  );

  const changeHotkey = useCallback(
    async (hotkey: string) => {
      if (!config) throw new Error("配置尚未加载");
      await persist({ ...config, hotkey });
      setHotkeyWarning(null);
    },
    [config, persist],
  );

  /** Direct-view hotkeys are optional: a slot taken by another app leaves the
   * setting saved and reports through the usual hotkey-warning banner. */
  const changeDirectHotkeys = useCallback(
    async (directHotkeys: LauncherConfig["directHotkeys"]) => {
      if (!config) throw new Error("配置尚未加载");
      await persist({ ...config, directHotkeys });
    },
    [config, persist],
  );

  /** Saves clipboard settings. Enabling/disabling recording also goes through
   * the config so launcher.json stays the single source of truth. */
  const changeClipboard = useCallback(
    async (patch: Partial<ClipboardSettings>) => {
      if (!config) throw new Error("配置尚未加载");
      const next = { ...config.clipboard, ...patch };
      await persist({ ...config, clipboard: next });
      if (next.history) void readClips(false, false);
    },
    [config, persist, readClips],
  );

  /** Saves the web-search fallback settings (kept out of launcher.json). */
  const changeFallback = useCallback(async (patch: Partial<SearchFallback>) => {
    if (!fallback) throw new Error("设置尚未加载");
    const next = { ...fallback, ...patch };
    setFallback(await api.setSearchFallback(next));
  }, [fallback]);

  const clearClipHistory = useCallback(async () => {
    setClips(await api.clearClips());
    setClipImages({});
    setClipCurrent(false);
  }, []);

  /** "重新扫描": looks for apps installed since the last scan. */
  const rescan = useCallback(async () => {
    setBusy(true);
    try {
      const added = await api.rescanEntries();
      await refresh();
      setFeedback({
        kind: "info",
        text: added > 0 ? `已重新扫描，新增 ${added} 个入口` : "已重新扫描，没有发现新程序",
      });
    } catch (error) {
      setFeedback({ kind: "error", text: errorText(error) });
    } finally {
      setBusy(false);
    }
  }, [refresh]);

  /** Opens the clipboard-history view from the tray. */
  const openHistoryView = useCallback(() => {
    setPanel({ type: "none" });
    setQuery("");
    setClipFilter("all");
    setClipActive(0);
    setView("history");
    void readClips(true, true);
    requestAnimationFrame(focusInput);
  }, [focusInput, readClips]);

  const openNotesView = useCallback(() => {
    setPanel({ type: "none" });
    setQuery("");
    setNoteActive(0);
    setView("notes");
    void readNotes();
    requestAnimationFrame(focusInput);
  }, [focusInput, readNotes]);

  useEffect(() => {
    const dispose = onOpenHistory(() => openHistoryView());
    return () => {
      void dispose.then((off) => off());
    };
  }, [openHistoryView]);

  const openSkillsView = useCallback(() => {
    setPanel({ type: "none" });
    setQuery("");
    setSkillGroup("all");
    setSkillActive(0);
    setView("skills");
    void readSkills();
    requestAnimationFrame(focusInput);
  }, [focusInput, readSkills]);

  useEffect(() => {
    const dispose = onOpenNotes(() => openNotesView());
    return () => {
      void dispose.then((off) => off());
    };
  }, [openNotesView]);

  useEffect(() => {
    const dispose = onOpenSkills(() => openSkillsView());
    return () => {
      void dispose.then((off) => off());
    };
  }, [openSkillsView]);

  const changeAutostart = useCallback(async (enabled: boolean) => {
    const actual = await api.setAutostart(enabled);
    setAutostart(actual);
  }, []);

  const cycleView = useCallback(
    (direction: 1 | -1) => {
      const order: View[] = ["search", "history", "notes", "skills"];
      const next = order[(order.indexOf(view) + direction + order.length) % order.length];
      if (next === "history") openHistoryView();
      else if (next === "notes") openNotesView();
      else if (next === "skills") openSkillsView();
      else {
        setView("search");
        requestAnimationFrame(focusInput);
      }
    },
    [view, openHistoryView, openNotesView, openSkillsView, focusInput],
  );

  // ----- row helpers ------------------------------------------------------
  /** `/name` on the clipboard: what you type to invoke the skill. */
  const copySkill = useCallback(async (skill: SkillItem) => {
    await navigator.clipboard?.writeText(`/${skill.name}`);
    setFeedback({ kind: "info", text: `已复制 /${skill.name}` });
  }, []);

  /** Pastes `/name` into the window the user came from. */
  const pasteSkill = useCallback(async (skill: SkillItem) => {
    void api.setClipboardPaused(true);
    await api.pasteText(`/${skill.name}`);
  }, []);

  /** Copies a clipboard item found from the launch search. */
  const copyClipById = useCallback(async (id: string) => {
    try {
      await api.copyClip(id);
      setFeedback({ kind: "info", text: "已复制到剪贴板，可直接 Ctrl+V 粘贴" });
    } catch (error) {
      setFeedback({ kind: "error", text: errorText(error) });
    }
  }, []);

  /** Enter on the calculator row: the answer on the clipboard. */
  const copyCalc = useCallback(async (result: CalcResult) => {
    await navigator.clipboard?.writeText(result.value);
    setFeedback({ kind: "info", text: `已复制 ${result.value}` });
  }, []);

  const openSkillFile = useCallback(async (skill: SkillItem) => {
    try {
      await api.openSkill(skill.path);
    } catch (error) {
      setFeedback({ kind: "error", text: errorText(error) });
    }
  }, []);

  const skillActionsFor = useCallback(
    (skill: SkillItem): ActionItem[] => [
      { id: "copy", label: `复制 /${skill.name}`, hint: "Enter", run: () => copySkill(skill) },
      { id: "paste", label: "粘贴到原窗口", hint: "Ctrl+Enter", run: () => pasteSkill(skill) },
      { id: "open", label: "打开 SKILL.md", hint: "O", run: () => openSkillFile(skill) },
    ],
    [copySkill, pasteSkill, openSkillFile],
  );

  const openTarget = useCallback(async (target: string) => {
    await api.openClipTarget("open-url", target);
  }, []);

  const entryActions = useCallback(
    (row: ListRow): ActionItem[] => {
      if (row.type !== "entry") return [];
      const entry = row.entry;
      const items: ActionItem[] = [{ id: "launch", label: "打开", hint: "Enter", run: () => activate(entry) }];
      if (entry.kind === "program" || entry.kind === "file") {
        items.push({
          id: "run-as-admin",
          label: "以管理员身份运行",
          run: () => api.advancedLaunch(entry.id, "run-as-admin" satisfies EntryActionId),
        });
      }
      if (entry.kind !== "url" && (entry.kind === "folder" || entry.kind === "program" || entry.kind === "file")) {
        items.push({
          id: "reveal",
          label: "打开所在位置",
          run: () => api.advancedLaunch(entry.id, "reveal" satisfies EntryActionId),
        });
      }
      if (entry.kind !== "folder") {
        items.push({
          id: "copy-target",
          label: "复制路径",
          run: () => navigator.clipboard?.writeText(entry.target),
        });
      }
      items.push({
        id: "save-note",
        label: "存为便签（记下这条）",
        run: async () => {
          const note = await api.captureNote(`${entry.name}\n${entry.target}`);
          setFeedback({ kind: "info", text: `已存为便签「${noteTitle(note)}」` });
        },
      });
      items.push({
        id: "edit",
        label: "编辑入口",
        run: () => setPanel({ type: "editor", entry }),
      });
      return items;
    },
    [activate],
  );

  const clipActionsFor = useCallback(
    (item: ClipItem, semantic: ClipboardAction[]): ActionItem[] => {
      const items: ActionItem[] = [
        { id: "paste", label: "粘贴到原窗口", hint: "Ctrl+Enter", run: () => pasteClip(item) },
        { id: "copy", label: "复制", hint: "Enter", run: () => copyClip(item) },
      ];
      if (item.files?.length) {
        items.push({
          id: "reveal-files",
          label: "打开所在位置",
          run: () => api.revealClipFiles(item.id),
        });
      }
      if (item.kind === "text") {
        items.push({ id: "copy-clean", label: "纯文本粘贴（合并换行）", run: () => copyClean(item) });
        items.push({ id: "save-note", label: "存为便签", hint: "Ctrl+N", run: () => saveClipAsNote(item) });
      }
      for (const action of semantic) {
        if (action.id === "open-url" && action.target) {
          const target = action.target;
          items.push({
            id: action.id,
            label: action.label,
            run: () => api.openClipTarget("open-url", target),
          });
        } else if (action.id === "open-folder" && action.target) {
          const target = action.target;
          items.push({
            id: action.id,
            label: action.label,
            run: async () => {
              for (const path of target.split("\n")) {
                await api.openClipTarget("reveal", path);
              }
            },
          });
        } else if (action.id === "copy-color" || action.id === "copy-time") {
          const text = action.target ?? "";
          items.push({
            id: action.id,
            label: action.label,
            run: async () => {
              await navigator.clipboard?.writeText(text);
              setClipFeedback({ kind: "info", text: action.label });
            },
          });
        } else if (action.id === "format-json") {
          items.push({
            id: action.id,
            label: action.label,
            run: async () => {
              const formatted = JSON.stringify(JSON.parse(item.text ?? ""), null, 2);
              await navigator.clipboard?.writeText(formatted);
              setClipFeedback({ kind: "info", text: "已复制格式化后的 JSON" });
            },
          });
        }
      }
      items.push({
        id: "pin",
        label: item.pinned ? "取消固定" : "固定",
        hint: "Ctrl+P",
        run: () => togglePin(item),
      });
      items.push({ id: "delete", label: "删除", hint: "Del", danger: true, run: () => deleteClip(item) });
      return items;
    },
    [pasteClip, copyClip, copyClean, saveClipAsNote, togglePin, deleteClip],
  );

  const noteActionsFor = useCallback(
    (note: NoteItem): ActionItem[] => [
      { id: "paste", label: "粘贴到原窗口", hint: "Ctrl+Enter", run: () => pasteNote(note.id) },
      { id: "copy", label: "复制（展开片段）", hint: "Enter", run: () => copyNote(note.id) },
      { id: "edit", label: "编辑", run: () => openNoteEditor(note) },
      {
        id: "pin",
        label: note.pinned ? "取消置顶" : "置顶",
        hint: "Ctrl+P",
        run: () => toggleNotePin(note),
      },
      { id: "delete", label: "删除", hint: "Del", danger: true, run: () => deleteNote(note) },
    ],
    [pasteNote, copyNote, openNoteEditor, toggleNotePin, deleteNote],
  );

  const systemActionsFor = useCallback(
    (command: SystemCommand): ActionItem[] => {
      const run = async () => {
        if (command.confirm && !window.confirm(command.confirm)) return;
        await api.runSystemCommand(command.id satisfies SystemCommandId);
      };
      return [
        { id: "run", label: `运行「${command.name}」`, hint: "Enter", run, danger: Boolean(command.confirm) },
      ];
    },
    [],
  );

  /** Opens the view behind a built-in row. */
  const openCommand = useCallback(
    (id: "clipboard" | "notes" | "skills") => {
      if (id === "clipboard") openHistoryView();
      else if (id === "notes") openNotesView();
      else openSkillsView();
    },
    [openHistoryView, openNotesView, openSkillsView],
  );

  /** Opens the Ctrl+K menu for whatever the current view selects. */
  const openActionMenu = useCallback(() => {
    let items: ActionItem[] = [];
    if (historyOpen) {
      const item = filteredClips[clipActive];
      if (item) items = clipActionsFor(item, clipActions);
    } else if (notesOpen) {
      const note = filteredNotes[noteActive];
      if (note) items = noteActionsFor(note);
    } else if (skillsOpen) {
      const skill = visibleSkills[skillActive];
      if (skill) items = skillActionsFor(skill);
    } else if (noteMode) {
      const note = visibleNotes[noteActive];
      if (note) items = noteActionsFor(note);
    } else {
      const row = rows[activeIndex];
      if (!row) return;
      if (row.type === "entry") items = entryActions(row);
      else if (row.type === "note") items = noteActionsFor(row.note);
      else if (row.type === "system") items = systemActionsFor(row.command);
      else if (row.type === "command") {
        const anchor = inputRef.current?.getBoundingClientRect();
        void anchor;
        items = [
          {
            id: "open",
            label: `打开「${row.command.name}」`,
            hint: "Enter",
            run: () => openCommand(row.command.id),
          },
        ];
      }
    }
    if (items.length === 0) return;
    setActionMenu({ items, index: 0 });
  }, [
    historyOpen,
    notesOpen,
    noteMode,
    filteredClips,
    clipActive,
    clipActions,
    clipActionsFor,
    filteredNotes,
    noteActive,
    visibleNotes,
    noteActionsFor,
    rows,
    activeIndex,
    entryActions,
    systemActionsFor,
    openHistoryView,
    openNotesView,
    openCommand,
    skillsOpen,
    visibleSkills,
    skillActive,
    skillActionsFor,
  ]);

  const runAction = useCallback(
    async (action: ActionItem) => {
      setActionMenu(null);
      setFeedback(null);
      try {
        await action.run();
      } catch (error) {
        setFeedback({ kind: "error", text: errorText(error) });
      }
    },
    [],
  );

  const onActionMenuKey = useCallback(
    (event: ReactKeyboardEvent) => {
      if (!actionMenu) return false;
      const { items, index } = actionMenu;
      switch (event.key) {
        case "ArrowDown":
          event.preventDefault();
          setActionMenu({ items, index: (index + 1) % items.length });
          return true;
        case "ArrowUp":
          event.preventDefault();
          setActionMenu({ items, index: (index - 1 + items.length) % items.length });
          return true;
        case "Enter":
          event.preventDefault();
          void runAction(items[index]);
          return true;
        case "Escape":
          event.preventDefault();
          setActionMenu(null);
          return true;
        case "Ctrl+k":
          return true;
        default:
          return false;
      }
    },
    [actionMenu, runAction],
  );

  /** `/name` on the clipboard: what you type to invoke the skill. */
  // ----- row activation ---------------------------------------------------
  const activateRow = useCallback(
    (row: ListRow) => {
      switch (row.type) {
        case "command":
          openCommand(row.command.id);
          break;
        case "clip":
          void copyClipById(row.clip.id);
          break;
        case "skill":
          // Enter on a skill row in the normal list goes to the sheet with
          // that skill selected, so ↑↓ and O keep working there.
          setSkillActive(Math.max(0, visibleSkills.findIndex((s) => s.name === row.skill.name)));
          openSkillsView();
          break;
        case "calc":
          void copyCalc(row.result);
          break;
        case "quicklink":
          void openTarget(row.target);
          break;
        case "search":
          void api
            .webSearch(row.query)
            .catch((error) => setFeedback({ kind: "error", text: errorText(error) }));
          break;
        case "note":
          void copyNote(row.note.id).catch((error) =>
            setFeedback({ kind: "error", text: errorText(error) }),
          );
          break;
        case "system": {
          const command = row.command;
          const run = async () => {
            if (command.confirm && !window.confirm(command.confirm)) return;
            try {
              await api.runSystemCommand(command.id);
            } catch (error) {
              setFeedback({ kind: "error", text: errorText(error) });
            }
          };
          void run();
          break;
        }
        case "entry":
          void activate(row.entry);
          break;
      }
    },
    [activate, copyNote, copySkill, copyCalc, copyClipById, openTarget, openCommand],
  );

  const openNoteFromList = useCallback(
    (note: NoteItem) => {
      setOverlay({ kind: "note", id: note.id, title: noteTitle(note), content: note.content, color: note.color });
    },
    [],
  );

  /** Skills sheet keys: ↑↓ move, Enter copies `/name`, Ctrl+Enter pastes,
   * O opens SKILL.md, Tab cycles the views. */
  const onSkillKeyDown = (event: ReactKeyboardEvent) => {
    const active = visibleSkills[skillActive];
    const ctrl = event.ctrlKey || event.metaKey;
    switch (event.key) {
      case "Tab":
        event.preventDefault();
        cycleView(event.shiftKey ? -1 : 1);
        break;
      case "ArrowDown":
        event.preventDefault();
        if (visibleSkills.length) setSkillActive((i) => (i + 1) % visibleSkills.length);
        break;
      case "ArrowUp":
        event.preventDefault();
        if (visibleSkills.length) setSkillActive((i) => (i - 1 + visibleSkills.length) % visibleSkills.length);
        break;
      case "Enter":
        if (!active) break;
        event.preventDefault();
        if (ctrl) void pasteSkill(active);
        else void copySkill(active);
        break;
      default:
        if (event.key.toLowerCase() === "o" && active) {
          event.preventDefault();
          void openSkillFile(active);
        }
        break;
    }
  };

  // ----- keyboard ---------------------------------------------------------
  const onKeyDown = (event: ReactKeyboardEvent) => {
    // Escape is the global "leave" key: it hides the window from every screen
    // (search, clipboard, notes, settings, entry management and the editor) and
    // never walks back panel by panel.
    if (event.key === "Escape" && !isComposing(event) && !composingRef.current) {
      event.preventDefault();
      if (overlay) setOverlay(null);
      else void api.hideWindow();
      return;
    }
    // While an IME is composing, Enter/arrows belong to the candidate window.
    if (isComposing(event) || composingRef.current) return;
    // The overlay owns its own keys from here on.
    if (overlay) return;
    // The action menu sits above whichever view is open.
    if (actionMenu && onActionMenuKey(event)) return;
    // The panels handle their own keys from here on.
    if (panelOpen) return;

    const ctrl = event.ctrlKey || event.metaKey;
    // Ctrl+K / "→" on a selected row: the same secondary actions everywhere.
    if ((ctrl && event.key.toLowerCase() === "k") || (event.key === "ArrowRight" && !query)) {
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
          setClipActive(0);
          setQuery(prefix.text);
          void readClips(true, true);
          break;
        }
        if (prefix?.kind === "note") {
          const activeNote = visibleNotes[noteActive];
          if (activeNote) {
            void pasteNote(activeNote.id);
            break;
          }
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
      case "Delete":
      case "Backspace":
        if (ctrl && noteMode) {
          const activeNote = visibleNotes[noteActive];
          if (activeNote) {
            event.preventDefault();
            void deleteNote(activeNote);
          }
        }
        break;
      default:
        if (ctrl && event.key.toLowerCase() === "n" && !noteMode) {
          event.preventDefault();
          openNoteEditor(null);
        } else if (ctrl && event.key.toLowerCase() === "p") {
          if (noteMode) {
            const activeNote = visibleNotes[noteActive];
            if (activeNote) {
              event.preventDefault();
              void toggleNotePin(activeNote);
            }
          }
        }
        break;
    }
  };

  /** Clipboard history keys: ↑↓ move, Enter pastes or copies, Ctrl+C copies,
   * Ctrl+P pins, Delete removes, Ctrl+1..4 switch the type filter. */
  const onClipKeyDown = (event: ReactKeyboardEvent) => {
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
        if (config?.clipboard.pasteOnEnter) {
          void pasteClip(active);
        } else {
          // Ctrl+Enter always pastes, whatever the default is.
          if (ctrl) void pasteClip(active);
          else void copyClip(active);
        }
        break;
      case "Delete":
        if (active) {
          event.preventDefault();
          void deleteClip(active);
        }
        break;
      case " ":
        if (active) {
          event.preventDefault();
          setOverlay({ kind: "clip", item: active, image: clipImages[active.id] });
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
  };

  /** Notes keys: ↑↓ move, Enter pastes, Ctrl+Enter copies, E edits,
   * Space opens the preview, Ctrl+P pins, Delete removes. */
  const onNoteKeyDown = (event: ReactKeyboardEvent) => {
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
        if (active) {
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
  };

  const openAdd = (defaults?: { kind: EntryKind; target: string }): void => {
    setPanel({ type: "editor", entry: null, defaults });
  };

  const openSettings = (tab: SettingsTab): void => {
    setPanel({ type: "settings", tab });
    setFeedback(null);
  };

  /** Back arrow in the panel header: returns to the launcher list (Esc still
   * closes the window outright). */
  const closePanel = (): void => {
    setPanel({ type: "none" });
    requestAnimationFrame(focusInput);
  };

  // ----- render -----------------------------------------------------------
  if (!config) {
    return <div className="frame loading">加载中…</div>;
  }

  const viewLabel = VIEW_LABEL[view];
  const placeholder =
    view === "history"
      ? "搜索剪贴板文本或来源应用…"
      : view === "notes"
        ? "搜索便签；Ctrl+N 新建…"
        : view === "skills"
          ? "搜索技能…"
          : noteMode
            ? "输入便签内容，回车即保存…"
            : skillMode
              ? "搜索技能…"
              : "搜索程序、命令、便签或技能；n 记便签，c 剪贴板，s 技能…";

  return (
    <div className="frame" onKeyDown={onKeyDown}>
      {panel.type === "editor" ? (
        <EntryEditor
          initial={panel.entry}
          defaults={panel.defaults}
          onSave={saveEntry}
          onCancel={() => {
            setPanel({ type: "manage" });
            setFeedback(null);
          }}
        />
      ) : panel.type === "manage" ? (
        <ManageEntries
          entries={entries}
          icons={icons}
          configError={configError}
          onAdd={() => openAdd()}
          onEdit={(entry) => setPanel({ type: "editor", entry })}
          onDelete={deleteEntry}
          onClose={closePanel}
        />
      ) : panel.type === "settings" ? (
        <Settings
          tab={panel.tab}
          shortcuts={{
            hotkey: config.hotkey,
            onHotkeyChange: changeHotkey,
            directHotkeys: config.directHotkeys,
            onDirectHotkeysChange: changeDirectHotkeys,
          }}
          clipboard={{
            clipboard: config.clipboard,
            clipboardPath,
            clipboardBroken,
            onClipboardChange: changeClipboard,
            onClipClear: clearClipHistory,
            onPause: pauseRecording,
            privacyPause,
          }}
          search={{ fallback, onFallbackChange: changeFallback }}
          data={{
            portable: dataInfo?.portable ?? false,
            warning: dataInfo?.portableWarning ?? false,
            configDir: dataInfo?.configDir ?? "",
            portableDir: dataInfo?.portableDir ?? "",
            restarting,
            onRestart: async () => {
              setRestarting(true);
              try {
                await api.restartApp();
              } finally {
                // The window closes with the old process; if it did not, let
                // the button be pressed again.
                setRestarting(false);
              }
            },
          }}
          notes={{
            path: notesPath,
            broken: notesBroken,
            count: notes.length,
            markdownDir: config.clipboard.notesDir ?? "",
            onMarkdownDirChange: (dir) => changeClipboard({ notesDir: dir }),
          }}
          general={{
            entries,
            autostart,
            configError,
            busy,
            onAutostartChange: changeAutostart,
            onRescan: rescan,
          }}
          onTab={openSettings}
          onManage={() => setPanel({ type: "manage" })}
          onClose={closePanel}
        />
      ) : panel.type === "note" ? (
        <NoteEditor
          note={panel.note}
          onSave={async (draft) => {
            await saveNote(draft);
          }}
          onCancel={closePanel}
          onCopy={copyNote}
          onPaste={pasteNote}
          onDelete={deleteNote}
          onToggleTodo={toggleNoteTodo}
        />
      ) : (
        <>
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
              aria-label={
                panelOpen ? "设置内的搜索框只供输入，按 Esc 关闭窗口" : `在${viewLabel}中搜索`
              }
              aria-controls={historyOpen ? "clips" : notesOpen ? "notes" : "results"}
              aria-activedescendant={
                historyOpen
                  ? filteredClips[clipActive]
                    ? `clip-${filteredClips[clipActive].id}`
                    : undefined
                  : notesOpen
                    ? filteredNotes[noteActive]
                      ? `note-${filteredNotes[noteActive].id}`
                      : undefined
                    : rows[activeIndex]
                      ? rowDomId(rows[activeIndex])
                      : undefined
              }
              onChange={(e) => setQuery(e.target.value)}
            />
            {composing && <span className="composing">输入中</span>}
            <nav className="view-switch" role="tablist" aria-label="视图">
              {(["search", "history", "notes", "skills"] as View[]).map((value) => (
                <button
                  key={value}
                  type="button"
                  role="tab"
                  aria-selected={view === value}
                  className={cx("view-tab", view === value && "is-on")}
                  title={`${VIEW_LABEL[value]}（Tab 切换）`}
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => {
                    if (value === "history") openHistoryView();
                    else if (value === "notes") openNotesView();
                    else if (value === "skills") openSkillsView();
                    else {
                      setView("search");
                      requestAnimationFrame(focusInput);
                    }
                  }}
                >
                  {VIEW_LABEL[value]}
                </button>
              ))}
            </nav>
            <button
              type="button"
              className="icon-button"
              title="管理入口：添加、编辑、删除"
              aria-label="管理入口"
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => setPanel({ type: "manage" })}
            >
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <path d="M4 7h16M4 12h16M4 17h10" />
              </svg>
            </button>
            <button
              type="button"
              className="icon-button"
              title={`设置：快捷键（当前 ${config.hotkey}）、剪贴板、便签、开机启动`}
              aria-label="设置"
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => openSettings("shortcuts")}
            >
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <circle cx="12" cy="12" r="3" />
                <path d="M12 3v2.2M12 18.8V21M4.9 4.9l1.6 1.6M17.5 17.5l1.6 1.6M3 12h2.2M18.8 12H21M4.9 19.1l1.6-1.6M17.5 6.5l1.6-1.6" />
              </svg>
            </button>
          </header>

          {configError && (
            <div className="error banner" role="alert">
              <span>{configError}</span>
              {startFresh ? (
                <span className="banner-action">原文件已备份为 *.broken-*.json</span>
              ) : (
                <button
                  type="button"
                  className="button ghost small"
                  onClick={() => {
                    void api
                      .resetConfig()
                      .then((fresh) => {
                        setConfig(fresh);
                        setConfigError(null);
                        setStartFresh(true);
                        setFeedback({ kind: "info", text: "原配置已备份，可以重新添加入口了" });
                      })
                      .catch((e) => setFeedback({ kind: "error", text: String(e) }));
                  }}
                >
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
                onClick={() => openSettings("shortcuts")}
              >
                去修改
              </button>
            </div>
          )}
          {prefix?.kind === "note" && prefix.text.trim() && (
            <p className="notice banner" role="status">
              回车记下便签：「{prefix.text.trim().slice(0, 60)}」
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
                onClick={() => void pauseRecording(false)}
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

          {skillsOpen ? (
            <SkillsBoard
              view={skillsView}
              loading={skillsLoading}
              query={query}
              group={skillGroup}
              activeIndex={skillActive}
              onGroup={(group) => {
                setSkillGroup(group);
                setSkillActive(0);
              }}
              onHover={setSkillActive}
              onCopy={(skill) => void copySkill(skill)}
              onPaste={(skill) => void pasteSkill(skill)}
              onOpenFile={(skill) => void openSkillFile(skill)}
              onRefresh={() => void readSkills(true)}
            />
          ) : notesOpen ? (
            <NoteList
              notes={filteredNotes}
              activeIndex={noteActive}
              query={query}
              onHover={setNoteActive}
              onOpen={openNoteFromList}
              onPaste={(note) => void pasteNote(note.id)}
              onPin={(note) => void toggleNotePin(note)}
              onDelete={(note) => void deleteNote(note)}
              onNew={() => openNoteEditor(null)}
            />
          ) : historyOpen ? (
            <ClipList
              items={filteredClips}
              images={clipImages}
              activeIndex={clipActive}
              query={query}
              current={clipCurrent}
              onHover={setClipActive}
              onPaste={(item) => void pasteClip(item)}
              onCopy={(item) => void copyClip(item)}
              onPin={(item) => void togglePin(item)}
              onDelete={(item) => void deleteClip(item)}
              onSaveNote={(item) => void saveClipAsNote(item)}
              onPreview={(item) => setOverlay({ kind: "clip", item, image: clipImages[item.id] })}
            />
          ) : noteMode ? (
            <NoteList
              notes={visibleNotes}
              activeIndex={noteActive}
              query={prefix?.kind === "note" ? prefix.text : query}
              onHover={setNoteActive}
              onOpen={openNoteFromList}
              onPaste={(note) => void pasteNote(note.id)}
              onPin={(note) => void toggleNotePin(note)}
              onDelete={(note) => void deleteNote(note)}
              onNew={(text = prefix?.kind === "note" ? prefix.text.trim() : "") =>
                text ? void captureNote(text) : openNoteEditor(null)
              }
            />
          ) : (
            <main className="body" id="results">
              {configError && !editable ? (
                <div className="empty">
                  <p className="empty-title">配置文件损坏</p>
                  <p className="empty-hint">
                    原文件已保留在 {configError.match(/[A-Z]:\\[^，]+/)?.[0] ?? "配置目录"}。
                    修复后重新呼出即可加载；如需放弃原内容，请点击上方“备份后重新开始”。
                  </p>
                </div>
              ) : entries.length === 0 ? (
                <EmptyFirst onAdd={() => openAdd()} />
              ) : rows.length === 0 ? (
                <div className="empty">
                  <p className="empty-title">
                    {`没有匹配「${query.trim()}」的入口`}
                  </p>
                  <p className="empty-hint">
                    试试名称、拼音或文件名；也可以用 n 记便签、c 搜剪贴板。
                  </p>
                  <button type="button" className="button primary" onClick={() => openAdd()}>
                    添加入口
                  </button>
                </div>
              ) : (
                <ResultList
                  rows={rows}
                  icons={icons}
                  query={searchText}
                  activeIndex={activeIndex}
                  onHover={setActiveIndex}
                  onActivate={activateRow}
                />
              )}
            </main>
          )}

          <footer className="statusbar">
            {skillsOpen || skillMode ? (
              <>
                <span>
                  <kbd>↑</kbd>
                  <kbd>↓</kbd> 选择
                </span>
                <span>
                  <kbd>Enter</kbd> 复制 /name
                </span>
                <span>
                  <kbd>Ctrl</kbd>+<kbd>Enter</kbd> 粘贴
                </span>
                <span>
                  <kbd>O</kbd> 打开 SKILL.md
                </span>
                <span className="spacer" />
                <span className="count">{skillsView?.skills.length ?? 0} 个技能</span>
              </>
            ) : notesOpen || noteMode ? (
              <>
                <span>
                  <kbd>↑</kbd>
                  <kbd>↓</kbd> 选择
                </span>
                <span>
                  <kbd>Enter</kbd> 粘贴
                </span>
                <span>
                  <kbd>Ctrl</kbd>+<kbd>Enter</kbd> 复制
                </span>
                <span>
                  <kbd>Space</kbd> 预览
                </span>
                <span>
                  <kbd>Ctrl</kbd>+<kbd>K</kbd> 更多
                </span>
                <span className="spacer" />
                <span className="count">{notes.length} 条便签</span>
              </>
            ) : historyOpen ? (
              <>
                <span>
                  <kbd>↑</kbd>
                  <kbd>↓</kbd> 选择
                </span>
                <span>
                  <kbd>Enter</kbd> {config.clipboard.pasteOnEnter ? "粘贴" : "复制"}
                </span>
                <span>
                  <kbd>Ctrl</kbd>+<kbd>Enter</kbd> 粘贴
                </span>
                <span>
                  <kbd>Ctrl</kbd>+<kbd>P</kbd> 固定
                </span>
                <span>
                  <kbd>Del</kbd> 删除
                </span>
                <span>
                  <kbd>Ctrl</kbd>+<kbd>1</kbd>…<kbd>4</kbd> 筛选
                </span>
                <span className="spacer" />
                <span className="count" title={`最多保存 ${config.clipboard.limit} 条`}>
                  {clips.length} / {config.clipboard.limit} 条
                </span>
              </>
            ) : (
              <>
                <span>
                  <kbd>↑</kbd>
                  <kbd>↓</kbd> 选择
                </span>
                <span>
                  <kbd>Enter</kbd> 打开
                </span>
                <span>
                  <kbd>Tab</kbd> 切换视图
                </span>
                <span className="spacer" />
                <span className="count" title={`便签 ${notes.length} 条，剪贴板 ${clips.length} 条`}>
                  {notes.length} 便签 · {clips.length} 剪贴
                </span>
                <button
                  type="button"
                  className="count count-button"
                  title="打开快捷键设置"
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => openSettings("shortcuts")}
                >
                  {config.hotkey} 呼出 · {entries.length} 个入口
                </button>
              </>
            )}
          </footer>
        </>
      )}

      {actionMenu && (
        <div className="action-menu" role="menu" aria-label="更多操作">
          {actionMenu.items.length > 0 && (
            <p className="action-menu-title">操作</p>
          )}
          <ul>
            {actionMenu.items.map((item, index) => (
              <li key={item.id}>
                <button
                  type="button"
                  role="menuitem"
                  className={cx("action-item", index === actionMenu.index && "is-active", item.danger && "danger-text")}
                  onMouseMove={() => {
                    if (index !== actionMenu.index) setActionMenu({ ...actionMenu, index });
                  }}
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={() => void runAction(item)}
                >
                  <span>{item.label}</span>
                  {item.hint && <kbd>{item.hint}</kbd>}
                </button>
              </li>
            ))}
          </ul>
        </div>
      )}

      {overlay && (
        <Overlay
          overlay={overlay}
          onToggleTodo={(line) => {
            if (overlay.kind !== "note") return;
            const note = notes.find((n) => n.id === overlay.id);
            if (note) {
              toggleNoteTodo(note, line).catch((error) =>
                setFeedback({ kind: "error", text: errorText(error) }),
              );
            }
          }}
          onCopyClean={(item) => void copyClean(item)}
          onSubmit={(copy) => {
            if (overlay.kind === "clip") {
              if (copy) void copyClean(overlay.item);
              else void pasteClip(overlay.item);
            } else if (copy) {
              void copyNote(overlay.id);
            } else {
              void pasteNote(overlay.id);
            }
          }}
          onClose={() => setOverlay(null)}
        />
      )}
    </div>
  );
}

/** Tab labels for the view switcher. */
export const VIEW_LABEL: Record<View, string> = {
  search: "启动",
  history: "剪贴板",
  notes: "便签",
  skills: "技能",
};

function EmptyFirst({ onAdd }: { onAdd: () => void }) {
  return (
    <div className="empty">
      <p className="empty-title">正在带入系统里的程序</p>
      <p className="empty-hint">
        开始菜单、桌面、App Paths 和 Microsoft Store 应用会在后台自动加入，
        通常几秒内完成；也可以直接手动添加。
      </p>
      <button type="button" className="button primary" onClick={onAdd}>
        手动添加
      </button>
    </div>
  );
}
