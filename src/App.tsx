import { useCallback, useEffect, useLayoutEffect, useMemo, useReducer, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { api, ConfigReceipts } from "./lib/api";
import { bootTiming, onClipboardChanged, onNotesChanged } from "./lib/events";
import { useComposing } from "./lib/ime";
import { useTransientFeedback } from "./lib/feedback";
import {
  useAutostartChanged,
  useBlurGuard,
  useConfigChanged,
  useEntriesImported,
  useEscapeToHide,
  useHotkeyWarningEvent,
  useOpenViewEvents,
  usePointerInteraction,
  useShowHideEvents,
  useViewHeight,
} from "./lib/windowEvents";
import { useSystemTheme } from "./lib/theme";
import { useFileSearch, visibleFileWord } from "./lib/fileSearch";
import { useEntryIcons } from "./lib/entryIcons";
import { useClipboardCurrent, useClipMedia } from "./lib/clipMedia";
import type {
  ActionItem,
  ClipItem,
  ClipboardAction,
  ClipboardSettings,
  AppSettingsView,
  DataInfo,
  EntryActionId,
  EntryKind,
  Feedback,
  FileHit,
  FolderOpener,
  LauncherConfig,
  LauncherEntry,
  NoteDraft,
  NoteItem,
  NotesView,
  RestoreConfigBackup,
  SearchFallback,
  SkillItem,
  SkillsView,
  SystemCommandId,
  View,
} from "./lib/types";
import { cleanText, clipPreview, EMPTY_CLIP_SNAPSHOT, filterClips, latestClipSnapshot, type ClipFilter } from "./lib/clips";
import { filterNotes, noteTitle } from "./lib/notes";
import { rowDomId, type ListRow, type SystemCommand } from "./lib/commands";
import { calculate, type CalcResult } from "./lib/calculator";
import { resolveQuicklink } from "./lib/quicklinks";
import { canBuildQr } from "./lib/qrSvg";
import { errorText } from "./lib/errors";
import { SkillsBoard } from "./components/SkillsBoard";
import {
  DEFAULT_SKILL_GROUP,
  defaultSkillGroup,
  selectedSkillIndex,
  visibleSkillGroup,
  visibleSkillItems,
} from "./lib/skills";
import { EntryEditor } from "./components/EntryEditor";
import { ClipList } from "./components/ClipList";
import { NoteList } from "./components/NoteList";
import { NoteEditor } from "./components/NoteEditor";
import { Overlay, type OverlayState } from "./components/Overlay";
import { Settings, type SettingsTab } from "./components/Settings";
import { ManageEntries } from "./components/ManageEntries";
import { TopBar } from "./components/TopBar";
import { SearchBanners } from "./components/SearchBanners";
import { SearchBody } from "./components/SearchBody";
import { StatusBar } from "./components/StatusBar";
import { ViewTiles } from "./components/ViewTiles";
import { ActionMenu } from "./components/ActionMenu";
import { dockEntries as dockEntriesOf } from "./lib/dock";
import { FILE_PREFIX, QR_PREFIX, matchPrefix, qrTileContent } from "./lib/launcherSearch";
import { buildLauncherRows } from "./lib/searchRows";
import {
  handleActionMenuKey,
  handleClipKeyDown,
  handleLauncherKeyDown,
  handleNoteKeyDown,
  handleSkillKeyDown,
} from "./lib/launcherKeys";

const EMPTY_ENTRIES: LauncherEntry[] = [];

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

export function App() {
  const [config, setConfig] = useState<LauncherConfig | null>(null);
  const [configError, setConfigError] = useState<string | null>(null);
  const [warnings, setWarnings] = useState<string[]>([]);
  const [query, setQuery] = useState("");
  const [activeIndex, setActiveIndex] = useState(0);
  const [panel, setPanel] = useState<Panel>({ type: "none" });
  const [feedback, setFeedback] = useState<Feedback | null>(null);
  // A config file that cannot be read must not be silently replaced; editing is
  // blocked until the user explicitly starts over.
  const [startFresh, setStartFresh] = useState(false);
  const [configReceipts] = useState(() => new ConfigReceipts(({ config: next, error, warnings: notices }) => {
    setConfig(next);
    setConfigError(error);
    setWarnings(notices);
    setStartFresh(false);
  }));
  const restoringConfig = useRef(false);
  // A configured hotkey that could not be registered must be visible, not
  // silently ignored.
  const [hotkeyWarning, setHotkeyWarning] = useState<string | null>(null);
  const [autostart, setAutostart] = useState(false);
  // The clipboard and the notes are built-in rows; each view opens from its
  // row, the tray, its prefix or the default-view setting.
  const [view, setView] = useState<View>("search");
  const [showGeneration, setShowGeneration] = useState<number | null>(null);
  const [{ items: clips }, setClips] = useReducer(latestClipSnapshot, EMPTY_CLIP_SNAPSHOT);
  const clipViewRequest = useRef(0);
  const privacyRequest = useRef(0);
  const [clipFilter, setClipFilter] = useState<ClipFilter>("all");
  const [clipFeedback, setClipFeedback] = useState<Feedback | null>(null);
  const [clipboardBroken, setClipboardBroken] = useState(false);
  const [clipboardPath, setClipboardPath] = useState("");
  const [clipActive, setClipActiveState] = useState(0);
  const clipActiveRef = useRef(0);
  clipActiveRef.current = clipActive;
  /** The hover handler for the history rows: stable, so memoised rows do not
   * re-render on every mouse move. */
  const hoverClip = useCallback((index: number) => {
    // Hover fires while the wheel moves; skip the state write when the row
    // under the cursor is still the active one.
    if (index !== clipActiveRef.current) setClipActiveState(index);
  }, []);
  // Seconds left of the user's "pause recording" (0: recording normally).
  const [privacyPause, setPrivacyPause] = useState(0);
  const [clipActions, setClipActions] = useState<ClipboardAction[]>([]);
  const [notes, setNotes] = useState<NoteItem[]>([]);
  const [noteActive, setNoteActive] = useState(0);
  const [notesPath, setNotesPath] = useState("");
  const [notesBroken, setNotesBroken] = useState(false);
  const [markdownReport, setMarkdownReport] = useState<Pick<NotesView, "markdownDir" | "markdownWarning"> | null>(null);
  const markdownReadId = useRef(0);
  // Skills cheat sheet ("Skills 速查"): read from SKILL.md files on demand.
  const [skillsView, setSkillsView] = useState<SkillsView | null>(null);
  const [skillsLoading, setSkillsLoading] = useState(false);
  const [skillGroup, setSkillGroup] = useState<string | null>(DEFAULT_SKILL_GROUP);
  const [showPassiveSkills, setShowPassiveSkills] = useState(false);
  const [skillPath, setSkillPath] = useState<string | null>(null);
  const skillReadId = useRef(0);
  /** Pinned: losing focus no longer hides the window. */
  const [pinned, setPinned] = useState(false);
  // Web-search fallback (off unless the user turns it on in settings).
  const [fallback, setFallback] = useState<SearchFallback | null>(null);
  // Folder opener (system association or Arke) plus whether Arke is installed.
  const [appSettings, setAppSettings] = useState<AppSettingsView | null>(null);
  // Ctrl+K / "→" action menu over the selected row.
  const [actionMenu, setActionMenu] = useState<{ items: ActionItem[]; index: number } | null>(null);
  const [overlay, setOverlay] = useState<OverlayState | null>(null);
  useLayoutEffect(() => {
    setOverlay((current) => {
      if (current?.kind !== "clip") return current;
      const item = clips.find((clip) => clip.id === current.item.id);
      return item === current.item ? current : item ? { kind: "clip", item } : null;
    });
  }, [clips]);
  const [busy, setBusy] = useState(false);
  // Portable layout from the backend ("数据" tab); null until loaded.
  const [dataInfo, setDataInfo] = useState<DataInfo | null>(null);
  const [restarting, setRestarting] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);
  const { composing, composingRef } = useComposing();
  useSystemTheme();
  usePointerInteraction();

  const entries = config?.entries ?? EMPTY_ENTRIES;
  const icons = useEntryIcons(entries);
  // The dock's two rows hold the pinned programs, most used first; anything
  // past the tenth slot stays in the list below.
  const docked = useMemo(() => dockEntriesOf(entries), [entries]);
  const panelOpen = panel.type !== "none";
  const editable = !configError || startFresh;
  const historyOpen = view === "history" && panel.type === "none";
  const clipCurrent = useClipboardCurrent(historyOpen ? clips[0]?.id : undefined);
  const media = useClipMedia(clips, overlay?.kind === "clip" ? overlay.item : undefined);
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
  // "qr <text>" is a one-line command, not a prefix that changes the search:
  // the row below offers the QR overlay and everything else still searches.
  const qrText = useMemo(() => {
    const match = QR_PREFIX.exec(query);
    const text = match?.[1].trim() ?? "";
    return text ? text : null;
  }, [query]);
  const fileQuery = useMemo(() => {
    const match = FILE_PREFIX.exec(query);
    const word = match?.[1]?.trim() ?? "";
    return word || null;
  }, [query]);
  const visibleWord = visibleFileWord(
    fileQuery, view, showGeneration, panelOpen || overlay !== null || actionMenu !== null || !config || !editable,
  );
  const [fileState, invalidateFileSearch] = useFileSearch(visibleWord, api.everythingSearch);
  const fileHits = fileState?.status === "success" ? fileState.hits : null;
  const fileActionsBlocked = fileQuery !== null && fileHits === null;
  const quicklink = useMemo(
    () => (noteMode || skillMode || prefix || qrText || fileQuery ? null : resolveQuicklink(entries, query)),
    [entries, query, noteMode, skillMode, prefix, qrText, fileQuery],
  );
  const rows = useMemo(
    () =>
      buildLauncherRows({
        noteMode,
        skillMode,
        prefix,
        notes,
        skills: skillsView?.skills ?? [],
        searchText,
        fileActionsBlocked,
        quicklink,
        entries,
        docked,
        calc,
        qrText,
        fileHits,
        fallback,
      }),
    [entries, docked, notes, skillsView, searchText, noteMode, skillMode, prefix, calc, quicklink, qrText, fileActionsBlocked, fileHits, fallback],
  );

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
  const currentSkillGroup = visibleSkillGroup(skillsView, skillGroup);
  const visibleSkills = useMemo(
    () => visibleSkillItems(skillsView, currentSkillGroup, query, showPassiveSkills),
    [skillsView, currentSkillGroup, query, showPassiveSkills],
  );
  const skillActive = selectedSkillIndex(visibleSkills, skillPath);

  // ----- bootstrap -------------------------------------------------------
  const refresh = useCallback(() => configReceipts.read(api.loadConfig), [configReceipts]);

  const restoreBackup = useCallback(async (request: RestoreConfigBackup) => {
    // Also guard a second settings session opened before an earlier restore replied.
    if (restoringConfig.current) throw new Error("已有配置恢复操作正在进行，请稍后重试。");
    restoringConfig.current = true;
    try {
      configReceipts.commit(await api.restoreConfigBackup(request));
    } finally {
      restoringConfig.current = false;
    }
  }, [configReceipts]);

  /** "备份后重新开始" on the broken-config banner. */
  const resetConfig = useCallback(() => {
    void api
      .resetConfig()
      .then((fresh) => {
        if (configReceipts.commit(fresh)) setStartFresh(true);
        setFeedback({ kind: "info", text: "原配置已备份，可以重新添加入口了" });
      })
      .catch((e) => setFeedback({ kind: "error", text: String(e) }));
  }, [configReceipts]);

  const commitConfig = useCallback(
    (next: LauncherConfig) => {
      configReceipts.commit(next);
    },
    [configReceipts],
  );

  const readNotes = useCallback(async (settingsDir?: string) => {
    const request = ++markdownReadId.current;
    try {
      const view = await api.notesView();
      // Reading the export status must not replace the live note list.
      if (settingsDir === undefined) {
        setNotes(view.notes);
        setNotesPath(view.path);
        setNotesBroken(view.broken);
      }
      if (request === markdownReadId.current) {
        setMarkdownReport({ markdownDir: view.markdownDir, markdownWarning: view.markdownWarning });
      }
    } catch (error) {
      if (settingsDir !== undefined && request === markdownReadId.current) {
        setMarkdownReport({ markdownDir: settingsDir, markdownWarning: `无法读取 Markdown 同步状态：${errorText(error)}` });
      }
    }
  }, []);

  const readSkills = useCallback(async (force = false) => {
    const request = ++skillReadId.current;
    setSkillsLoading(true);
    try {
      const next = await api.skillsView(force);
      if (request === skillReadId.current) {
        setSkillsView(next);
        setSkillGroup((current) =>
          current === DEFAULT_SKILL_GROUP ? defaultSkillGroup(next) : visibleSkillGroup(next, current),
        );
        setSkillPath((current) => next.skills.some((item) => item.path === current) ? current : null);
      }
    } catch {
      // A missing folder or a locked file: the sheet shows what it has.
    } finally {
      if (request === skillReadId.current) setSkillsLoading(false);
    }
  }, []);

  useTransientFeedback(feedback, setFeedback);
  useTransientFeedback(clipFeedback, setClipFeedback);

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
    api.appSettings().then(setAppSettings).catch(() => undefined);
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
  }, [refresh, readNotes, readSkills]);

  // The backend imports Start Menu / desktop / Store apps in the background on
  // startup; reload once it is done so results appear without a manual scan.
  useEntriesImported(refresh);
  useViewHeight(view, showGeneration);
  useHotkeyWarningEvent(setHotkeyWarning);

  // ----- clipboard history ------------------------------------------------
  const readClips = useCallback(async () => {
    const request = ++clipViewRequest.current;
    const privacy = privacyRequest.current;
    try {
      const result = await api.clipboardView(false, false);
      setClips({ revision: result.revision, items: result.items });
      if (request !== clipViewRequest.current) return;
      setClipboardPath(result.path);
      setClipboardBroken(result.broken);
      if (privacy === privacyRequest.current) setPrivacyPause(result.privacyRemaining);
    } catch (error) {
      setClipFeedback({ kind: "error", text: errorText(error) });
    }
  }, [setClips]);

  useEffect(() => {
    let disposed = false;
    const subscription = onClipboardChanged(setClips);
    void subscription.then(() => {
      if (!disposed) void readClips();
    });
    return () => {
      disposed = true;
      void subscription.then((off) => off());
    };
  }, [readClips, setClips]);
  useEffect(() => {
    const dispose = onNotesChanged((items) => setNotes(items));
    return () => {
      void dispose.then((off) => off());
    };
  }, []);

  useEffect(() => {
    if (historyOpen) void readClips();
  }, [historyOpen, readClips]);

  useEffect(() => {
    if (clipActive >= filteredClips.length) {
      setClipActiveState(Math.max(0, filteredClips.length - 1));
    }
  }, [filteredClips.length, clipActive]);

  useEffect(() => {
    setClipActiveState(0);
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
      } catch (error) {
        setClipFeedback({ kind: "error", text: errorText(error) });
      }
    },
    [],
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
      const request = ++privacyRequest.current;
      const remaining = await api.setClipboardPrivacyPause(paused);
      if (request !== privacyRequest.current) return;
      ++privacyRequest.current;
      setPrivacyPause(remaining);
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
    if (!window.confirm(`删除便签「${noteTitle(note)}」？此操作无法撤销。`)) return;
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

  /** Drops any sub-view and the typed prefix, back to the launch list. */
  const backToSearchView = useCallback(() => {
    setPanel({ type: "none" });
    setQuery("");
    setActiveIndex(0);
    setView("search");
    requestAnimationFrame(focusInput);
  }, [focusInput]);
  const closeOverlay = useCallback(() => setOverlay(null), []);
  const closeActionMenu = useCallback(() => setActionMenu(null), []);
  useEscapeToHide({
    overlayOpen: overlay !== null,
    actionMenuOpen: actionMenu !== null,
    view,
    composingRef,
    onCloseOverlay: closeOverlay,
    onCloseActionMenu: closeActionMenu,
    onBackToSearch: backToSearchView,
  });

  // Each show resets the launcher to a clean state and focuses the input;
  // hiding clears transient UI. Config/autostart updates arrive from the backend.
  useShowHideEvents({
    focusInput,
    readNotes,
    readSkills,
    invalidateFileSearch,
    setPanel,
    setFeedback,
    setClipFeedback,
    setActionMenu,
    setOverlay,
    setQuery,
    setActiveIndex,
    setClipActiveState,
    setClipFilter,
    setSkillGroup,
    setShowPassiveSkills,
    setSkillPath,
    setShowGeneration,
    setView,
    setPinned,
  });
  // Keep the blur-guard in sync so focus loss never drops unsaved edits.
  // An open note editor protects its draft; the action menu, overlay and the
  // notes list get the same protection because they are part of the task.
  useBlurGuard(panelOpen || actionMenu !== null || overlay !== null || notesOpen || pinned);
  useConfigChanged(commitConfig);
  useAutostartChanged(setAutostart);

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
      try {
        const saved = await api.saveConfig(next);
        configReceipts.commit(saved);
        return saved;
      } catch (error) {
        if (errorText(error).includes("配置已更新")) await refresh();
        throw error;
      }
    },
    [refresh, configReceipts],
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
    },
    [config, persist],
  );

  /** Pin keeps an entry above the most-used ones; the usage counts decide the
   * order below it. */
  const toggleEntryPin = useCallback(
    async (entry: LauncherEntry) => {
      if (!config) return;
      const next = {
        ...config,
        entries: config.entries.map((e) => (e.id === entry.id ? { ...e, pinned: !e.pinned } : e)),
      };
      try {
        await persist(next);
        setFeedback({ kind: "info", text: entry.pinned ? "已取消置顶" : "已置顶" });
      } catch (error) {
        setFeedback({ kind: "error", text: errorText(error) });
      }
    },
    [config, persist],
  );

  const deleteEntry = useCallback(    async (entry: LauncherEntry) => {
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
    },
    [config, persist],
  );

  /** Saves the web-search fallback settings (kept out of launcher.json). */
  const changeFallback = useCallback(async (patch: Partial<SearchFallback>) => {
    if (!fallback) throw new Error("设置尚未加载");
    const next = { ...fallback, ...patch };
    setFallback(await api.setSearchFallback(next));
  }, [fallback]);

  /** Folder opener (Explorer or Arke), stored outside launcher.json too. */
  const changeFolderOpener = useCallback(async (folderOpener: FolderOpener) => {
    const next = await api.setAppSettings({ ...appSettings?.settings, folderOpener });
    setAppSettings(next);
  }, [appSettings]);

  const changeEverythingExempt = useCallback(async (everythingExempt: string[] | null) => {
    const next = await api.setAppSettings({
      ...(appSettings?.settings ?? { folderOpener: "system" }),
      everythingExempt,
    });
    setAppSettings(next);
  }, [appSettings]);

  const clearClipHistory = useCallback(async () => {
    setClips(await api.clearClips());
  }, [setClips]);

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
    setClipActiveState(0);
    setView("history");
    requestAnimationFrame(focusInput);
  }, [focusInput]);

  const openNotesView = useCallback(() => {
    setPanel({ type: "none" });
    setQuery("");
    setNoteActive(0);
    setView("notes");
    void readNotes();
    requestAnimationFrame(focusInput);
  }, [focusInput, readNotes]);

  const openSkillsView = useCallback((path: string | null = null) => {
    setPanel({ type: "none" });
    setQuery("");
    const target = path ? skillsView?.skills.find((item) => item.path === path) : null;
    setSkillGroup(target ? target.category : defaultSkillGroup(skillsView));
    setShowPassiveSkills(Boolean(target?.passive));
    setSkillPath(path);
    setView("skills");
    void readSkills();
    requestAnimationFrame(focusInput);
  }, [focusInput, readSkills, skillsView]);

  useOpenViewEvents({ openHistory: openHistoryView, openNotes: openNotesView, openSkills: openSkillsView });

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

  /** A view tile: opens its view, or returns to the launch list when that
   * view is already showing. */
  const toggleView = useCallback(
    (next: "history" | "notes" | "skills") => {
      if (view === next) {
        setView("search");
        setQuery("");
        requestAnimationFrame(focusInput);
        return;
      }
      if (next === "history") openHistoryView();
      else if (next === "notes") openNotesView();
      else openSkillsView();
    },
    [view, openHistoryView, openNotesView, openSkillsView, focusInput],
  );

  // ----- row helpers ------------------------------------------------------
  /** Opens an Everything hit with its default program. */
  const openFileHit = useCallback(async (hit: FileHit) => {
    try {
      await api.openFile(hit.path);
      setActiveIndex(0);
    } catch (error) {
      setFeedback({ kind: "error", text: errorText(error) });
    }
  }, []);

  /** The invocation word on the clipboard: `/grill-me` for an invocable
   * skill, the Chinese command word (alias) for a passive one. */
  const skillInvocation = useCallback((skill: SkillItem) => {
    if (skill.slash) return `/${skill.slash}`;
    return skill.aliases?.[0] ?? skill.name;
  }, []);

  /** Enter: copy the invocation word; Ctrl+Enter: paste it into the window
   * the user came from. */
  const copySkill = useCallback(async (skill: SkillItem) => {
    const word = skillInvocation(skill);
    await navigator.clipboard?.writeText(word);
    setFeedback({ kind: "info", text: `已复制 ${word}` });
  }, [skillInvocation]);

  /** Pastes the invocation word into the window the user came from. */
  const pasteSkill = useCallback(
    async (skill: SkillItem) => {
      void api.setClipboardPaused(true);
      await api.pasteText(skillInvocation(skill));
    },
    [skillInvocation],
  );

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

  const openSkill = useCallback(async (skill: SkillItem) => {
    try {
      await api.openSkill(skill.path);
    } catch (error) {
      setFeedback({ kind: "error", text: errorText(error) });
    }
  }, []);
  const skillActionsFor = useCallback(
    (skill: SkillItem): ActionItem[] => [
      { id: "copy", label: `复制 ${skillInvocation(skill)}`, hint: "Enter", run: () => copySkill(skill) },
      { id: "paste", label: "粘贴到原窗口", hint: "Ctrl+Enter", run: () => pasteSkill(skill) },
      { id: "open", label: "打开 SKILL.md", run: () => openSkill(skill) },
    ],
    [copySkill, pasteSkill, openSkill, skillInvocation],
  );


  /** Text to QR code: the overlay asks the backend for the matrix. */
  const openQr = useCallback((text: string, label?: string) => {
    setOverlay({ kind: "qr", text, label: label ?? "二维码" });
  }, []);

  /** The QR tile: encodes the search text straight away; with nothing to
   * encode it seeds `qr ` so the user types the content and presses Enter. */
  const openQrTile = useCallback(() => {
    const text = qrTileContent(query);
    if (text) {
      openQr(text);
      return;
    }
    setView("search");
    setQuery("qr ");
    requestAnimationFrame(focusInput);
  }, [query, openQr, focusInput]);

  /** A note to QR code: the backend expands {date}/{time}/{clipboard}. */
  const openNoteQr = useCallback((note: NoteItem) => {
    setOverlay({ kind: "qr", noteId: note.id, label: noteTitle(note) });
  }, []);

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
      if (entry.kind === "url") {
        items.push({ id: "qr", label: "生成二维码", run: () => openQr(entry.target, entry.name) });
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
        id: "pin",
        label: entry.pinned ? "取消置顶" : "置顶",
        hint: "Ctrl+P",
        run: () => toggleEntryPin(entry),
      });
      items.push({
        id: "edit",
        label: "编辑入口",
        run: () => setPanel({ type: "editor", entry }),
      });
      return items;
    },
    [activate, toggleEntryPin, openQr],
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
      if (canBuildQr(item)) {
        items.push({ id: "qr", label: "生成二维码", run: () => openQr(item.text ?? "") });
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
    [pasteClip, copyClip, copyClean, saveClipAsNote, togglePin, deleteClip, openQr],
  );

  const noteActionsFor = useCallback(
    (note: NoteItem): ActionItem[] => [
      { id: "paste", label: "粘贴到原窗口", hint: "Ctrl+Enter", run: () => pasteNote(note.id) },
      { id: "copy", label: "复制（展开片段）", hint: "Enter", run: () => copyNote(note.id) },
      { id: "edit", label: "编辑", run: () => openNoteEditor(note) },
      { id: "qr", label: "生成二维码", run: () => openNoteQr(note) },
      {
        id: "pin",
        label: note.pinned ? "取消置顶" : "置顶",
        hint: "Ctrl+P",
        run: () => toggleNotePin(note),
      },
      { id: "delete", label: "删除", hint: "Del", danger: true, run: () => deleteNote(note) },
    ],
    [pasteNote, copyNote, openNoteEditor, openNoteQr, toggleNotePin, deleteNote],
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

  const onActionMenuKey = (event: ReactKeyboardEvent) =>
    handleActionMenuKey(event, { menu: actionMenu, setMenu: setActionMenu, runAction });

  // ----- row activation  /** `/name` on the clipboard: what you type to invoke the skill. */
  // ----- row activation ---------------------------------------------------
  const activateRow = useCallback(
    (row: ListRow) => {
      switch (row.type) {
        case "command":
          openCommand(row.command.id);
          break;
        case "qr":
          openQr(row.text);
          break;
        case "file":
          void openFileHit(row.hit);
          break;
        case "clip":
          void copyClipById(row.clip.id);
          break;
        case "skill":
          openSkillsView(row.skill.path);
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
    [activate, copyNote, copyCalc, copyClipById, openTarget, openCommand, openSkillsView],
  );

  const openNoteFromList = useCallback(
    (note: NoteItem) => {
      setOverlay({ kind: "note", id: note.id, title: noteTitle(note), content: note.content, color: note.color });
    },
    [],
  );


  const onSkillKeyDown = (event: ReactKeyboardEvent) =>
    handleSkillKeyDown(event, { visibleSkills, skillActive, setSkillPath, cycleView, copySkill, pasteSkill });

  // ----- keyboard ---------------------------------------------------------
  const onClipKeyDown = (event: ReactKeyboardEvent) =>
    handleClipKeyDown(event, {
      filteredClips,
      clipActive,
      setClipActive: setClipActiveState,
      setClipFilter,
      cycleView,
      pasteOnEnter: config?.clipboard.pasteOnEnter ?? false,
      query,
      copyClip,
      pasteClip,
      deleteClip,
      togglePin,
      saveClipAsNote,
      openClipOverlay: (item) => setOverlay({ kind: "clip", item }),
    });

  const onNoteKeyDown = (event: ReactKeyboardEvent) =>
    handleNoteKeyDown(event, {
      filteredNotes,
      noteActive,
      setNoteActive,
      cycleView,
      query,
      copyNote,
      pasteNote,
      deleteNote,
      toggleNotePin,
      openNoteFromList,
      openNoteEditor,
    });

  const onKeyDown = (event: ReactKeyboardEvent) =>
    handleLauncherKeyDown(event, {
      composing: composingRef.current,
      overlayOpen: overlay !== null,
      actionMenuOpen: actionMenu !== null,
      onActionMenuKey,
      panelOpen,
      view,
      query,
      editable,
      docked,
      activate,
      rows,
      notesOpen,
      onNoteKeyDown,
      historyOpen,
      onClipKeyDown,
      skillsOpen,
      onSkillKeyDown,
      openActionMenu,
      cycleView,
      noteMode,
      visibleNotes,
      noteActive,
      setNoteActive,
      activeIndex,
      setActiveIndex,
      prefix,
      setView,
      setClipFilter,
      setClipActiveState,
      setQuery,
      filteredNotes,
      pasteNote,
      openNoteEditor,
      captureNote,
      activateRow,
      toggleNotePin,
      toggleEntryPin,
    });

  const openAdd = (defaults?: { kind: EntryKind; target: string }): void => {
    setPanel({ type: "editor", entry: null, defaults });
  };

  const openSettings = (tab: SettingsTab): void => {
    if (tab === "notes") void readNotes(config?.clipboard.notesDir ?? "");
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
              : "搜索程序、文件或命令；n 记便签，c 剪贴板，s 技能，qr 生成二维码，f 搜文件…";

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
          onTogglePin={toggleEntryPin}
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
          search={{
            fallback,
            onFallbackChange: changeFallback,
            appSettings,
            onFolderOpenerChange: changeFolderOpener,
            onEverythingExemptChange: changeEverythingExempt,
          }}
          data={{
            portable: dataInfo?.portable ?? false,
            warning: dataInfo?.portableWarning ?? false,
            configDir: dataInfo?.configDir ?? "",
            dataDir: dataInfo?.dataDir ?? "",
            onRestore: restoreBackup,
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
            markdownWarning: markdownReport?.markdownDir === (config.clipboard.notesDir ?? "") ? markdownReport.markdownWarning : null,
            onMarkdownDirChange: async (dir) => {
              await changeClipboard({ notesDir: dir });
              await readNotes(dir);
            },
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
          <TopBar
            inputRef={inputRef}
            query={query}
            placeholder={placeholder}
            ariaLabel={panelOpen ? "设置内的搜索框只供输入，按 Esc 关闭窗口" : `在${viewLabel}中搜索`}
            ariaControls={historyOpen ? "clips" : notesOpen ? "notes" : skillsOpen ? "skills-board" : "results"}
            ariaActiveDescendant={
              historyOpen
                ? filteredClips[clipActive]
                  ? `clip-${filteredClips[clipActive].id}`
                  : undefined
                : notesOpen
                  ? filteredNotes[noteActive]
                    ? `note-${filteredNotes[noteActive].id}`
                    : undefined
                  : skillsOpen
                    ? visibleSkills[skillActive] ? `skill-card-${skillActive}` : undefined
                    : rows[activeIndex]
                    ? rowDomId(rows[activeIndex])
                    : undefined
            }
            composing={composing}
            onQueryChange={(value) => {
              setQuery(value);
              if (skillsOpen) setSkillPath(null);
            }}
            pinned={pinned}
            onTogglePinned={() => setPinned((value) => !value)}
            hotkey={config.hotkey}
            onOpenSettings={() => openSettings("shortcuts")}
          />

          <ViewTiles
            view={view}
            onClipboard={() => toggleView("history")}
            onNotes={() => toggleView("notes")}
            onSkills={() => toggleView("skills")}
            onQr={openQrTile}
          />

          <SearchBanners
            configError={configError}
            startFresh={startFresh}
            onResetConfig={resetConfig}
            warnings={warnings}
            hotkeyWarning={hotkeyWarning}
            onOpenShortcuts={() => openSettings("shortcuts")}
            notePrefixText={prefix?.kind === "note" ? prefix.text.trim() : ""}
            feedback={feedback}
            privacyPause={privacyPause}
            onResumeRecording={() => void pauseRecording(false)}
            clipFeedback={clipFeedback}
          />

          {skillsOpen ? (
            <SkillsBoard
              view={skillsView}
              loading={skillsLoading}
              query={query}
              group={currentSkillGroup}
              items={visibleSkills}
              activeIndex={skillActive}
              showPassive={showPassiveSkills}
              onTogglePassive={() => setShowPassiveSkills((value) => !value)}
              onGroup={(group) => {
                setQuery("");
                setSkillGroup(group);
                setShowPassiveSkills(false);
                setSkillPath(null);
              }}
              onHover={(index) => setSkillPath(visibleSkills[index]?.path ?? null)}
              onCopy={(skill) => void copySkill(skill)}
              onPaste={(skill) => void pasteSkill(skill)}
              onRefresh={() => void readSkills(true)}
              onEditLayout={() => {
                void api
                  .openSkillLayout()
                  .then(() => setFeedback({ kind: "info", text: "改完 skills-layout.json 后点刷新" }))
                  .catch((error) => setFeedback({ kind: "error", text: errorText(error) }));
              }}
            />
          ) : notesOpen ? (
            <NoteList
              notes={filteredNotes}
              activeIndex={noteActive}
              query={query}
              onHover={setNoteActive}
              onOpen={openNoteFromList}
              onEdit={openNoteEditor}
              onPaste={(note) => void pasteNote(note.id)}
              onPin={(note) => void toggleNotePin(note)}
              onDelete={(note) => void deleteNote(note)}
              onNew={() => openNoteEditor(null)}
              onQr={openNoteQr}
            />
          ) : historyOpen ? (
            <ClipList
              items={filteredClips}
              images={media.thumbs}
              onNeedThumb={media.needThumb}
              activeIndex={clipActive}
              query={query}
              current={clipCurrent}
              onHover={hoverClip}
              onPaste={(item) => void pasteClip(item)}
              onCopy={(item) => void copyClip(item)}
              onPin={(item) => void togglePin(item)}
              onDelete={(item) => void deleteClip(item)}
              onSaveNote={(item) => void saveClipAsNote(item)}
              onQr={(item) => openQr(item.text ?? "", clipPreview(item).slice(0, 40))}
              onPreview={(item) => setOverlay({ kind: "clip", item })}
            />
          ) : noteMode ? (
            <NoteList
              notes={visibleNotes}
              activeIndex={noteActive}
              query={prefix?.kind === "note" ? prefix.text : query}
              onHover={setNoteActive}
              onOpen={openNoteFromList}
              onEdit={openNoteEditor}
              onPaste={(note) => void pasteNote(note.id)}
              onPin={(note) => void toggleNotePin(note)}
              onDelete={(note) => void deleteNote(note)}
              onNew={() => {
                const text = prefix?.kind === "note" ? prefix.text.trim() : "";
                if (text) void captureNote(text);
                else openNoteEditor(null);
              }}
              onQr={openNoteQr}
            />
          ) : (
            <>
              <SearchBody
                entries={entries}
                docked={docked}
                icons={icons}
                fileState={fileState}
                configError={configError}
                editable={editable}
                query={query}
                rows={rows}
                searchText={searchText}
                activeIndex={activeIndex}
                fileActionsBlocked={fileActionsBlocked}
                onLaunchEntry={(entry) => void activate(entry)}
                onUnpinEntry={(entry) => void toggleEntryPin(entry)}
                onManage={() => setPanel({ type: "manage" })}
                onAdd={() => openAdd()}
                onHoverRow={setActiveIndex}
                onActivateRow={activateRow}
                onTogglePinEntry={(entry) => void toggleEntryPin(entry)}
              />
            </>
          )}

          <StatusBar
            skillMode={skillMode}
            skillsOpen={skillsOpen}
            totalSkills={skillsView?.skills.length ?? 0}
            visibleSkills={visibleSkills.length}
            currentSkillGroup={currentSkillGroup}
            notesOpen={notesOpen}
            noteMode={noteMode}
            noteCount={notes.length}
            historyOpen={historyOpen}
            pasteOnEnter={config.clipboard.pasteOnEnter}
            clipCount={clips.length}
            clipLimit={config.clipboard.limit}
            fileActionsBlocked={fileActionsBlocked}
            query={query}
            entryCount={entries.length}
            hotkey={config.hotkey}
            onOpenShortcuts={() => openSettings("shortcuts")}
          />
        </>
      )}

      {actionMenu && (
        <ActionMenu
          menu={actionMenu}
          onHover={(index) => {
            if (index !== actionMenu.index) setActionMenu({ ...actionMenu, index });
          }}
          onRun={(item) => void runAction(item)}
        />
      )}

      {overlay && (
        <Overlay
          overlay={
            overlay.kind === "clip" ? { ...overlay, image: media.image } : overlay
          }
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
          onOpenQr={(text) => setOverlay({ kind: "qr", text, label: "二维码" })}
          onOpenNoteQr={(noteId) => {
            const note = notes.find((item) => item.id === noteId);
            setOverlay({ kind: "qr", noteId, label: note ? noteTitle(note) : "二维码" });
          }}
          onCopyText={(text) => {
            void api.copyQrText(text).catch(() => undefined);
          }}
          onSubmit={(copy) => {
            if (overlay.kind === "clip") {
              if (copy) void copyClean(overlay.item);
              else void pasteClip(overlay.item);
            } else if (overlay.kind === "note") {
              if (copy) void copyNote(overlay.id);
              else void pasteNote(overlay.id);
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
