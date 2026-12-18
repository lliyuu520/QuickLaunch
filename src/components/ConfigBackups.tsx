import { useEffect, useMemo, useRef, useSyncExternalStore } from "react";
import { api } from "../lib/api";
import { errorText } from "../lib/errors";
import type { ConfigBackupList, RestoreConfigBackup } from "../lib/types";

type Restore = (request: RestoreConfigBackup) => Promise<void>;
type Notice = { kind: "ok" | "error"; text: string };
type Screen = (
  | { phase: "loading" | "restoring" }
  | { phase: "unavailable"; reason: string }
  | { phase: "ready"; list: ConfigBackupList; selected: string }
) & { notice?: Notice };

/** A selection belongs to the displayed list, never to a later config event. */
class BackupSession {
  private generation = 0;
  private screen: Screen = { phase: "loading" };
  private readonly listeners = new Set<() => void>();

  constructor(private readonly list: () => Promise<ConfigBackupList>, private readonly restore: Restore) {}

  snapshot = () => this.screen;
  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  };

  private display(screen: Screen) {
    this.screen = screen;
    for (const notify of this.listeners) notify();
  }

  close() { ++this.generation; }

  async read(notice = this.screen.notice) {
    const generation = ++this.generation;
    this.display({ phase: "loading", notice });
    try {
      const list = await this.list();
      if (generation === this.generation) this.display({ phase: "ready", list, selected: "", notice });
    } catch (error) {
      if (generation === this.generation) this.display({ phase: "unavailable", reason: errorText(error), notice });
    }
  }

  select(id: string) {
    const screen = this.screen;
    if (screen.phase !== "ready" || (id && !screen.list.backups.some((backup) => backup.id === id))) return;
    this.display({ phase: "ready", list: screen.list, selected: id });
  }

  async confirm() {
    const screen = this.screen;
    if (screen.phase !== "ready" || !screen.selected) return;
    const generation = ++this.generation;
    this.display({ phase: "restoring" });
    let notice: Notice;
    try {
      await this.restore({ id: screen.selected, expectedRevision: screen.list.revision });
      notice = { kind: "ok", text: "已恢复启动配置。" };
    } catch (error) {
      notice = { kind: "error", text: `恢复失败：${errorText(error)} 请重新选择备份。` };
    }
    if (generation === this.generation) await this.read(notice);
  }
}

export function ConfigBackups({ onRestore }: { onRestore: Restore }) {
  const session = useMemo(() => new BackupSession(api.listConfigBackups, onRestore), [onRestore]);
  const screen = useSyncExternalStore(session.subscribe, session.snapshot, session.snapshot);
  const selectRef = useRef<HTMLSelectElement>(null);
  useEffect(() => {
    void session.read();
    return () => session.close();
  }, [session]);

  const selected = screen.phase === "ready" && screen.list.backups.find((item) => item.id === screen.selected);
  const cancel = () => { session.select(""); selectRef.current?.focus(); };
  return (
    <section className="settings-section" aria-label="配置历史备份" onKeyDown={(event) => {
      if (selected && event.key === "Escape" && !event.nativeEvent.isComposing) {
        event.preventDefault();
        event.stopPropagation();
        cancel();
      }
    }}>
      <span className="label">配置历史备份</span>
      <p className="hint">仅启动配置，包括入口和快捷键；不包含便签或剪贴板内容。</p>
      {screen.notice && <p className={`notice ${screen.notice.kind}`} role={screen.notice.kind === "error" ? "alert" : "status"}>{screen.notice.text}</p>}
      {screen.phase === "loading" && <p className="hint" role="status">正在读取备份…</p>}
      {screen.phase === "restoring" && <p className="hint" role="status">正在恢复启动配置…</p>}
      {screen.phase === "unavailable" && <>
        <p className="notice error" role="alert">读取备份失败：{screen.reason}</p>
        <button type="button" className="button small" onClick={() => void session.read()}>重新读取备份</button>
      </>}
      {screen.phase === "ready" && (screen.list.backups.length === 0 ? (
        <p className="hint" role="status">暂无配置备份。</p>
      ) : (
        <>
          <label className="field">
            <span className="label">选择要恢复的备份</span>
            <select ref={selectRef} className="select" value={screen.selected} onChange={(event) => session.select(event.currentTarget.value)}>
              <option value="">请选择备份…</option>
              {screen.list.backups.map((item) => (
                <option key={item.id} value={item.id}>{new Date(item.createdAt).toLocaleString()} · 版本 {item.revision}</option>
              ))}
            </select>
          </label>
          {selected && <>
            <p className="notice warn">将用备份版本 {selected.revision} 替换当前启动配置（版本 {screen.list.revision}）。</p>
            <div className="row">
              <button type="button" className="button ghost small" onClick={cancel}>取消</button>
              <button type="button" className="button small" onClick={() => void session.confirm()}>确认恢复</button>
            </div>
          </>}
        </>
      ))}
    </section>
  );
}

if (import.meta.vitest) {
  const { it, expect } = import.meta.vitest;
  it("requires a fresh selection and confirmation, submits the list revision once, and preserves a refusal", async () => {
    const backup = { id: "opaque-id", revision: 3, createdAt: 1700000000123 };
    const requests: RestoreConfigBackup[] = [];
    let revision = 11;
    let refuse!: (error: Error) => void;
    const session = new BackupSession(
      async () => ({ revision, backups: [backup] }),
      (request: RestoreConfigBackup) => {
        requests.push(request);
        return new Promise<void>((_, reject) => { refuse = reject; });
      },
    );
    await session.read();
    await session.confirm();
    session.select(backup.id);
    expect(requests).toEqual([]);
    const pending = session.confirm();
    await session.confirm();
    expect(requests).toEqual([{ id: "opaque-id", expectedRevision: 11 }]);
    revision = 12;
    refuse(new Error("配置已更新"));
    await pending;
    expect(session.snapshot()).toMatchObject({
      phase: "ready", selected: "", list: { revision: 12 }, notice: { kind: "error", text: expect.stringContaining("配置已更新") },
    });
    await session.confirm();
    expect(requests).toHaveLength(1);
  });
}
