import { useRef, useState } from "react";
import type { ReactNode } from "react";
import { BackButton } from "./BackButton";
import { HotkeyRecorder } from "./HotkeyRecorder";
import type { ClipboardSettings, DirectHotkeys, LauncherEntry, SearchFallback } from "../lib/types";
import { cx } from "../lib/dom";
import { errorText } from "../lib/errors";
import { GLYPHS } from "./KindGlyph";
import { api } from "../lib/api";

export type SettingsTab = "shortcuts" | "clipboard" | "notes" | "search" | "data" | "general";

const TABS: [SettingsTab, string][] = [
  ["shortcuts", "快捷键"],
  ["clipboard", "剪贴板"],
  ["notes", "便签"],
  ["search", "搜索"],
  ["data", "数据"],
  ["general", "常规"],
];

interface ShortcutProps {
  hotkey: string;
  onHotkeyChange: (hotkey: string) => Promise<void>;
  directHotkeys: DirectHotkeys;
  onDirectHotkeysChange: (hotkeys: DirectHotkeys) => Promise<void>;
}

interface ClipboardProps {
  clipboard: ClipboardSettings;
  clipboardPath: string;
  clipboardBroken: boolean;
  onClipboardChange: (patch: Partial<ClipboardSettings>) => Promise<void>;
  onClipClear: () => Promise<void>;
  /** Stop recording for a few minutes (privacy pause). */
  onPause: (paused: boolean) => Promise<void>;
  /** Seconds left of that pause (0: not paused). */
  privacyPause: number;
}

interface DataProps {
  /** "便携模式" when QL_PORTABLE moved the data next to the exe. */
  portable: boolean;
  /** The portable folder also holds an installed copy's data. */
  warning: boolean;
  /** Folder holding launcher.json. */
  configDir: string;
  /** Root of the portable data folder (only in portable mode). */
  portableDir: string;
  /** True once the button started a new instance. */
  restarting: boolean;
  onRestart: () => Promise<void>;
}

interface SearchProps {
  /** Web-search fallback (kept in its own file, not launcher.json). */
  fallback: SearchFallback | null;
  onFallbackChange: (patch: Partial<SearchFallback>) => Promise<void>;
}

interface NotesProps {
  path: string;
  broken: boolean;
  count: number;
  /** Optional Markdown folder beside notes.json (Obsidian / synced folders). */
  markdownDir: string;
  onMarkdownDirChange: (dir: string) => Promise<void>;
}

interface GeneralProps {
  entries: LauncherEntry[];
  autostart: boolean;
  configError: string | null;
  /** A rescan is running. */
  busy: boolean;
  onAutostartChange: (enabled: boolean) => Promise<void>;
  onRescan: () => Promise<void>;
}

export interface SettingsProps {
  tab: SettingsTab;
  shortcuts: ShortcutProps;
  clipboard: ClipboardProps;
  notes: NotesProps;
  search: SearchProps;
  data: DataProps;
  general: GeneralProps;
  /** Entry points for each tab and the entry manager, e.g. the status bar
   * opening shortcuts directly or the header button opening entries. */
  onTab: (tab: SettingsTab) => void;
  onManage: () => void;
  onClose: () => void;
}

type Flash = { kind: "error" | "ok"; text: string };

function useFlash() {
  const [message, setMessage] = useState<Flash | null>(null);
  const show = async (action: () => Promise<void>, done?: string) => {
    setMessage(null);
    try {
      await action();
      if (done) setMessage({ kind: "ok", text: done });
    } catch (e) {
      setMessage({ kind: "error", text: String(e) });
    }
  };
  return { message, show };
}

function Message({ message }: { message: Flash | null }) {
  if (!message) return null;
  return (
    <p className={cx("notice", message.kind === "error" ? "error" : "ok")} role="status">
      {message.text}
    </p>
  );
}

const DIRECT_SLOTS: [keyof DirectHotkeys, string][] = [
  ["history", "剪贴板"],
  ["notes", "便签"],
  ["skills", "Skills 速查"],
];

/** Optional hotkeys that open one view straight away; blank means off. */
function DirectHotkeySettings({
  directHotkeys,
  onDirectHotkeysChange,
}: Pick<ShortcutProps, "directHotkeys" | "onDirectHotkeysChange">) {
  const [draft, setDraft] = useState(directHotkeys);
  const [message, setMessage] = useState<Flash | null>(null);
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState(directHotkeys);
  const dirty = DIRECT_SLOTS.some(([slot]) => draft[slot].trim() !== saved[slot]);

  const save = async () => {
    const next: DirectHotkeys = {
      history: draft.history.trim(),
      notes: draft.notes.trim(),
      skills: draft.skills.trim(),
    };
    setBusy(true);
    setMessage(null);
    try {
      await onDirectHotkeysChange(next);
      setSaved(next);
      setDraft(next);
      setMessage({ kind: "ok", text: "直达快捷键已保存" });
    } catch (e) {
      // Keep what the user typed so a malformed combination can be fixed.
      setMessage({ kind: "error", text: errorText(e) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="settings-section">
      <span className="label">直达快捷键（可选，默认关闭）</span>
      <Message message={message} />
      {DIRECT_SLOTS.map(([slot, label]) => (
        <div className="row" key={slot}>
          <span className="hint direct-label">{label}</span>
          <HotkeyRecorder
            compact
            value={draft[slot]}
            onChange={(value) => {
              setDraft((current) => ({ ...current, [slot]: value }));
              setMessage(null);
            }}
          />
          <input
            value={draft[slot]}
            spellCheck={false}
            placeholder={`唤起后直接打开${label}`}
            onChange={(e) => {
              setDraft((current) => ({ ...current, [slot]: e.target.value }));
              setMessage(null);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                void save();
              }
            }}
          />
          <button
            type="button"
            className="button ghost small"
            disabled={!draft[slot].trim() || busy}
            onClick={() => {
              setDraft((current) => ({ ...current, [slot]: "" }));
              setMessage(null);
            }}
          >
            清空
          </button>
        </div>
      ))}
      <div className="row">
        <button type="button" className="button" disabled={busy || !dirty} onClick={() => void save()}>
          保存直达快捷键
        </button>
      </div>
      <p className="hint">
        留空即关闭。与呼出快捷键或其他直达键相同的组合会被跳过并给出提示；被其他程序占用时设置照样保存，但需要换一个组合才会生效。
      </p>
    </section>
  );
}

function ShortcutSettings({ hotkey, onHotkeyChange, directHotkeys, onDirectHotkeysChange }: ShortcutProps) {
  const [draft, setDraft] = useState(hotkey);
  const [message, setMessage] = useState<Flash | null>(null);
  // The hotkey actually in effect, which differs from the config while a
  // configured one fails to register.
  const [active, setActive] = useState(hotkey);
  const [busy, setBusy] = useState(false);

  const save = async () => {
    const value = draft.trim();
    if (!value || value === hotkey) return;
    setBusy(true);
    setMessage(null);
    try {
      await onHotkeyChange(value);
      setActive(value);
      setDraft(value);
      setMessage({ kind: "ok", text: `快捷键已更新为 ${value}` });
    } catch (e) {
      // Keep what the user typed so they can correct it instead of retyping.
      setMessage({ kind: "error", text: String(e) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <Message message={message} />
      <section className="settings-section is-first">
        <span className="label">呼出快捷键</span>
        <HotkeyRecorder
          value={draft}
          onChange={(value) => {
            setDraft(value);
            setMessage(null);
          }}
        />
        <div className="row">
          <input
            value={draft}
            spellCheck={false}
            placeholder="例如 Ctrl+Alt+Space"
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                void save();
              }
            }}
          />
          <button
            type="button"
            className="button"
            disabled={busy || draft.trim() === active}
            onClick={() => void save()}
          >
            应用
          </button>
        </div>
        <p className="hint">
          格式：修饰键 + 主键，如 Ctrl+Alt+Space、Ctrl+Shift+K。当前生效：
          <strong>{active}</strong>
        </p>
        <p className="hint">新快捷键被其他程序占用时会提示，并继续使用原来的快捷键。</p>
      </section>
      <DirectHotkeySettings
        directHotkeys={directHotkeys}
        onDirectHotkeysChange={onDirectHotkeysChange}
      />
      <section className="settings-section">
        <span className="label">剪贴板里的按键</span>
        <p className="hint">
          <kbd>Tab</kbd> 在启动 / 剪贴板 / 便签之间切换；<kbd>Enter</kbd> 复制、<kbd>Ctrl</kbd>+<kbd>Enter</kbd>
          直接粘贴、<kbd>Ctrl</kbd>+<kbd>P</kbd> 固定、<kbd>Del</kbd> 删除、<kbd>Space</kbd> 预览全文；<kbd>Ctrl</kbd>+<kbd>1</kbd>
          …<kbd>4</kbd> 切换全部 / 文本 / 图片 / 已固定。搜索框输入 <kbd>n</kbd> 加空格可直接记便签，<kbd>c</kbd> 加空格搜剪贴板。
        </p>
      </section>
    </>
  );
}

function ClipboardSettings({
  clipboard,
  clipboardPath,
  clipboardBroken,
  onClipboardChange,
  onClipClear,
  onPause,
  privacyPause,
}: ClipboardProps) {
  const [ignoreDraft, setIgnoreDraft] = useState("");
  const [confirmClear, setConfirmClear] = useState(false);
  const { message, show } = useFlash();
  const enabled = clipboard.enabled;

  const change = (patch: Partial<ClipboardSettings>) =>
    show(() => onClipboardChange(patch));

  const addIgnored = async () => {
    const name = ignoreDraft.trim().toLowerCase();
    if (!name) return;
    setIgnoreDraft("");
    if (!clipboard.ignoredApps.includes(name)) {
      await change({ ignoredApps: [...clipboard.ignoredApps, name] });
    }
  };

  const removeIgnored = (name: string) =>
    change({ ignoredApps: clipboard.ignoredApps.filter((app) => app !== name) });

  const clearClips = () =>
    show(async () => {
      await onClipClear();
      setConfirmClear(false);
    }, "剪贴板历史已清空");

  // The privacy and storage block is the longest part of this tab; it only
  // shows the controls needed most often at the top, so scrolling is expected.
  const privacyRef = useRef<HTMLElement>(null);
  const scrollToPrivacy = () => privacyRef.current?.scrollIntoView({ block: "start" });

  return (
    <>
      <Message message={message} />
      <section className="settings-section is-first">
        <label className="checkbox">
          <input
            type="checkbox"
            checked={enabled}
            onChange={(e) => void change({ enabled: e.target.checked })}
          />
          <span>启用剪贴板历史</span>
        </label>
        <label className="checkbox">
          <input
            type="checkbox"
            checked={clipboard.history}
            disabled={!enabled}
            onChange={(e) => void change({ history: e.target.checked })}
          />
          <span>记录新复制的内容</span>
        </label>
        <label className="checkbox">
          <input
            type="checkbox"
            checked={clipboard.defaultView === "history"}
            disabled={!enabled}
            onChange={(e) =>
              void change({ defaultView: e.target.checked ? "history" : "search" })
            }
          />
          <span>呼出时直接显示剪贴板历史</span>
        </label>
        <label className="checkbox">
          <input
            type="checkbox"
            checked={clipboard.pasteOnEnter}
            disabled={!enabled}
            onChange={(e) => void change({ pasteOnEnter: e.target.checked })}
          />
          <span>回车直接粘贴到当前窗口</span>
        </label>
        <p className="hint">
          关闭时回车只复制，接下来自己按 Ctrl+V；Ctrl+Enter 始终直接粘贴。
          窗口打开及回填历史期间暂停记录，避免把自己写进去的内容再记一次。
        </p>

        <div className="row">
          <span className="hint">演示、共享屏幕或输入密码前，可以临时停止记录。</span>
          <span className="spacer" />
          {privacyPause > 0 ? (
            <span className="confirm">
              <span>还有 {Math.ceil(privacyPause / 60)} 分钟自动恢复</span>
              <button type="button" className="button small" onClick={() => void show(() => onPause(false))}>
                立即恢复
              </button>
            </span>
          ) : (
            <button
              type="button"
              className="button ghost small"
              disabled={!enabled}
              onClick={() => void show(() => onPause(true))}
            >
              暂停记录 5 分钟
            </button>
          )}
        </div>

        <div className="row">
          <span className="label">保存条数</span>
          <select
            className="select"
            value={clipboard.limit}
            disabled={!enabled}
            onChange={(e) => void change({ limit: Number(e.target.value) })}
          >
            {[50, 100, 200, 500].map((value) => (
              <option key={value} value={value}>
                {value} 条
              </option>
            ))}
          </select>
          <span className="hint">固定（Ctrl+P）的条目不计入上限。</span>
        </div>
        <div className="row">
          <span className="label">保留天数</span>
          <select
            className="select"
            value={clipboard.retentionDays ?? 0}
            disabled={!enabled}
            onChange={(e) => void change({ retentionDays: Number(e.target.value) })}
          >
            {[0, 7, 30, 90].map((days) => (
              <option key={days} value={days}>
                {days === 0 ? "永不自动删除" : `${days} 天`}
              </option>
            ))}
          </select>
          <span className="hint">超过天数的未固定内容会被删除；固定项一直保留。</span>
        </div>
        <div className="row">
          <span className="hint">忽略程序、数据位置与清空历史在下方“隐私与数据”。</span>
          <span className="spacer" />
          <button type="button" className="button ghost small" onClick={scrollToPrivacy}>
            查看
          </button>
        </div>
      </section>

      <section className="settings-section" ref={privacyRef}>
        <span className="label">隐私与数据</span>
        <div className="row">
          <span className="label">不记录这些程序</span>
          <input
            value={ignoreDraft}
            spellCheck={false}
            placeholder="输入 exe 名称，如 keepass.exe，回车添加"
            onChange={(e) => setIgnoreDraft(e.target.value)}
            onKeyDown={(e) => {
              if (e.key !== "Enter") return;
              e.preventDefault();
              void addIgnored();
            }}
          />
          <button type="button" className="button small" disabled={!ignoreDraft.trim()} onClick={() => void addIgnored()}>
            添加
          </button>
        </div>
        {clipboard.ignoredApps.length > 0 ? (
          <span className="token-row">
            {clipboard.ignoredApps.map((app) => (
              <span className="token" key={app}>
                {app}
                <button
                  type="button"
                  className="token-remove"
                  aria-label={`不再忽略 ${app}`}
                  onClick={() => void removeIgnored(app)}
                >
                  ×
                </button>
              </span>
            ))}
          </span>
        ) : (
          <p className="hint">没有忽略的程序；任意程序的复制都会记录。</p>
        )}
        <p className="hint">
          常见的密码管理器（1Password、KeePass）默认已在列表里；看起来像密码或密钥的内容也不会记录。
          复制文件时只记录文件路径。
        </p>
        {clipboardBroken && (
          <p className="notice warn" role="alert">
            上次的历史文件无法读取，已另存为 clipboard.broken-*.json，新的记录从空白开始。
          </p>
        )}
        <p className="hint">
          数据保存为文件夹里的 clipboard.json（全部历史）和 clipboard-images（图片），
          与入口配置分开存放，配置文件损坏不会连带历史。
        </p>
        <div className="row">
          <span className="hint path-hint" title={clipboardPath}>
            数据位置：{clipboardPath}
          </span>
          <span className="spacer" />
          {confirmClear ? (
            <span className="confirm">
              <span>清空全部记录？</span>
              <button type="button" className="button danger small" onClick={() => void clearClips()}>
                清空
              </button>
              <button type="button" className="button ghost small" onClick={() => setConfirmClear(false)}>
                取消
              </button>
            </span>
          ) : (
            <button type="button" className="button ghost small" onClick={() => setConfirmClear(true)}>
              清空历史
            </button>
          )}
        </div>
      </section>
    </>
  );
}

function GeneralSettings({
  entries,
  autostart,
  configError,
  busy,
  onAutostartChange,
  onRescan,
}: GeneralProps) {
  const { message, show } = useFlash();

  return (
    <>
      <Message message={message} />
      {configError && (
        <p className="error" role="alert">
          {configError}
        </p>
      )}
      <section className="settings-section is-first">
        <span className="label">启动</span>
        <label className="checkbox">
          <input
            type="checkbox"
            checked={autostart}
            onChange={() => void show(() => onAutostartChange(!autostart))}
          />
          <span>开机自动启动</span>
        </label>
        <p className="hint">开启后登录 Windows 时在后台运行，只占用托盘；托盘右键里也能切换。</p>
      </section>

      <section className="settings-section">
        <span className="label">入口</span>
        <span className="manage-count">
          <span className="result-icon">{GLYPHS.program}</span>
          共 {entries.length} 个入口
        </span>
        <p className="hint">
          添加、编辑、删除入口都在“管理入口”页里，用标题右侧的按钮进入；系统里的程序启动时会自动带入。
        </p>
        <div className="row">
          <span className="hint">新装了程序没出现？重新扫描开始菜单、桌面与 Store 应用。</span>
          <span className="spacer" />
          <button type="button" className="button small" disabled={busy} onClick={() => void show(onRescan)}>
            {busy ? "扫描中…" : "重新扫描"}
          </button>
        </div>
      </section>
    </>
  );
}

function NotesSettings({ path, broken, count, markdownDir, onMarkdownDirChange }: NotesProps) {
  const { message, show } = useFlash();

  const pick = async () => {
    const picked = await api.pickPath("folder");
    if (picked) await onMarkdownDirChange(picked.path);
  };

  return (
    <>
      <Message message={message} />
      <section className="settings-section is-first">
        <span className="label">便签</span>
        <p className="hint">
          共 {count} 条。搜索框输入 <kbd>n</kbd> 加空格再加内容，回车即保存；剪贴板行里「存为便签」也能一键保存。
          便签里支持 <kbd>- [ ]</kbd> 待办，以及 <kbd>{"{date}"}</kbd> <kbd>{"{time}"}</kbd> <kbd>{"{clipboard}"}</kbd> 片段。
        </p>
        {broken && (
          <p className="notice warn" role="alert">
            上次的便签文件无法读取，已另存为 notes.broken-*.json，新的便签从空白开始。
          </p>
        )}
        <p className="hint path-hint" title={path}>
          数据位置：{path}
        </p>
      </section>

      <section className="settings-section">
        <span className="label">Markdown 文件夹（可选）</span>
        <p className="hint">
          指定一个文件夹后，每条便签会同时写成一个 .md 文件（带 Frontmatter），可以直接用 Obsidian、OneDrive 或 Git 同步；
          notes.json 仍是唯一数据源。
        </p>
        <div className="row">
          <span className="hint path-hint" title={markdownDir}>
            {markdownDir || "未启用"}
          </span>
          <span className="spacer" />
          <button type="button" className="button small" onClick={() => void show(pick, "已导出便签到所选文件夹")}>
            {markdownDir ? "更换文件夹" : "选择文件夹"}
          </button>
          {markdownDir && (
            <button
              type="button"
              className="button ghost small"
              onClick={() => void show(() => onMarkdownDirChange(""), "已关闭 Markdown 导出")}
            >
              关闭
            </button>
          )}
        </div>
        <p className="hint">只写入以 ql-id 标记的文件，删除便签时会一并删除对应文件。</p>
      </section>
    </>
  );
}

const ENGINES: [SearchFallback["engine"], string, string][] = [
  ["bing", "Bing", "https://www.bing.com/search?q={query}"],
  ["google", "Google", "https://www.google.com/search?q={query}"],
  ["baidu", "百度", "https://www.baidu.com/s?wd={query}"],
  ["ddg", "DuckDuckGo", "https://duckduckgo.com/?q={query}"],
  ["custom", "自定义", ""],
];

function SearchSettings({ fallback, onFallbackChange }: SearchProps) {
  const { message, show } = useFlash();
  if (!fallback) return <p className="hint">正在读取设置…</p>;
  const template = ENGINES.find(([id]) => id === fallback.engine)?.[2] ?? "";

  return (
    <>
      <Message message={message} />
      <section className="settings-section is-first">
        <label className="checkbox">
          <input
            type="checkbox"
            checked={fallback.enabled}
            onChange={(e) => void show(() => onFallbackChange({ enabled: e.target.checked }))}
          />
          <span>搜索无结果时，提供「用网页搜索」</span>
        </label>
        <p className="hint">
          默认关闭。开启后，搜索框里没有任何匹配时会出现一行“用网页搜索「…」”，回车即在浏览器里打开；
          直接粘贴网址会直接打开，不受此开关影响。
        </p>
        <div className="row">
          <span className="label">搜索引擎</span>
          <select
            className="select"
            value={fallback.engine}
            disabled={!fallback.enabled}
            onChange={(e) =>
              void show(() =>
                onFallbackChange({ engine: e.target.value as SearchFallback["engine"] }),
              )
            }
          >
            {ENGINES.map(([id, label]) => (
              <option key={id} value={id}>
                {label}
              </option>
            ))}
          </select>
        </div>
        {fallback.engine === "custom" ? (
          <label className="field">
            <span className="label">自定义网址（用 {"{query}"} 表示搜索词）</span>
            <input
              value={fallback.template}
              spellCheck={false}
              placeholder="https://example.com/search?q={query}"
              onChange={(e) => void onFallbackChange({ template: e.target.value }).catch(() => undefined)}
            />
          </label>
        ) : (
          <p className="hint path-hint" title={template}>
            {template.replace("{query}", "…")}
          </p>
        )}
      </section>

      <section className="settings-section">
        <span className="label">快捷链接</span>
        <p className="hint">
          网址或程序入口的「目标」里写 {"{query}"} 就是一条快捷链接：在搜索框输入入口名加空格再加内容，
          回车即用这部分内容替换 {"{query}"}。例如 GitHub 的目标设为
          {" https://github.com/search?q={query}"}，输入 <kbd>gh tauri</kbd> 直接搜索。
        </p>
        <p className="hint">在「管理入口」里编辑任何网址入口即可；不需要额外配置。</p>
      </section>
    </>
  );
}

function DataSettings({ portable, warning, configDir, portableDir, restarting, onRestart }: DataProps) {
  const { message, show } = useFlash();
  return (
    <>
      <Message message={message} />
      <section className="settings-section is-first">
        <label className="checkbox">
          <input type="checkbox" checked={portable} disabled />
          <span>便携模式（QL_PORTABLE=1）</span>
        </label>
        <p className="hint">
          {portable
            ? "便携模式下，配置、剪贴板历史、便签、图标缓存和 WebView 数据都放在 exe 旁边的 data 文件夹，可以整体拷走。"
            : "常规模式：配置在用户的 AppData 目录里，由安装程序管理。"}
        </p>
        {warning && (
          <p className="notice warn" role="alert">
            这个文件夹里同时有已安装版本的卸载程序和 data 数据。便携实例会共用它们；
            想完全隔离，请把程序解压到一个新文件夹再启动。
          </p>
        )}
        <p className="hint path-hint" title={configDir}>
          配置位置：{configDir}
        </p>
        {portable && (
          <p className="hint path-hint" title={portableDir}>
            便携数据：{portableDir}
          </p>
        )}
      </section>

      <section className="settings-section">
        <span className="label">重启</span>
        <p className="hint">
          便携模式下，下载的新版本会出现在原来的 exe 旁边；点下面按钮结束当前进程并用旁边的 exe 重新启动。
          常规模式下请使用安装程序升级。
        </p>
        <div className="row">
          <span className="spacer" />
          <button type="button" className="button small" disabled={!portable || restarting} onClick={() => void show(onRestart)}>
            {restarting ? "正在重启…" : "重启应用"}
          </button>
        </div>
      </section>
    </>
  );
}

const TITLES: Record<SettingsTab, string> = {
  shortcuts: "快捷键",
  clipboard: "剪贴板",
  notes: "便签",
  search: "搜索",
  data: "数据",
  general: "常规",
};

const HINTS: Record<SettingsTab, string> = {
  shortcuts: "改呼出快捷键，查看剪贴板里的按键",
  clipboard: "记录开关、上限、隐私与清理",
  notes: "便签存储与 Markdown 导出",
  search: "网页搜索兜底与快捷链接",
  data: "数据位置与便携模式",
  general: "开机启动、入口与重新扫描",
};

/**
 * The settings screen. Entry management is a separate screen (`ManageEntries`);
 * this one holds only shortcuts, clipboard and general switches, each reachable
 * on its own tab.
 */
export function Settings({
  tab,
  shortcuts,
  clipboard,
  notes,
  search,
  data,
  general,
  onTab,
  onManage,
  onClose,
}: SettingsProps) {
  const body: ReactNode =
    tab === "shortcuts" ? (
      <ShortcutSettings {...shortcuts} />
    ) : tab === "clipboard" ? (
      <ClipboardSettings {...clipboard} />
    ) : tab === "notes" ? (
      <NotesSettings {...notes} />
    ) : tab === "search" ? (
      <SearchSettings {...search} />
    ) : tab === "data" ? (
      <DataSettings {...data} />
    ) : (
      <GeneralSettings {...general} />
    );

  return (
    <div className="settings">
      <header className="editor-head">
        <div className="head-title">
          <BackButton onBack={onClose} />
          <div>
            <h2>{TITLES[tab]}</h2>
            <p className="hint">{HINTS[tab]}</p>
          </div>
        </div>
        <button type="button" className="button ghost small" onClick={onManage}>
          管理入口
        </button>
      </header>

      <div className="segmented settings-tabs" role="tablist" aria-label="设置分类">
        {TABS.map(([value, label]) => (
          <button
            key={value}
            type="button"
            role="tab"
            aria-selected={tab === value}
            className={cx("segment", tab === value && "is-on")}
            onClick={() => onTab(value)}
          >
            {label}
          </button>
        ))}
      </div>

      <div className="panel-body">{body}</div>

      <footer className="editor-foot">
        <span className="hint">
          <kbd>Esc</kbd> 关闭窗口；在编辑入口时请先保存或点“取消”
        </span>
      </footer>
    </div>
  );
}
