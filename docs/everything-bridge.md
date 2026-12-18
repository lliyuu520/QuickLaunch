# Everything 桥接（`f <词>` 查全盘文件）

> **状态**：已实现（2026-12-15，issue #1，对应 `docs/feature-scan-and-dev-plan.md` 的 E.2）
> **性质**：通过 Everything 自带的命令行工具 `es.exe` 搜索全盘文件；**仅在显式文件查询时提示缺少 `es.exe`**，不新增设置项、不常驻进程、不自研索引。

## 1. 用法

- 启动视图输入 `f <关键词>` → 置顶显示最多 8 条文件结果（文件名 + 所在目录），回车用系统默认程序打开并隐藏窗口。
- `f <关键词>` 会区分等待、没有结果、缺少 `es.exe` 和查询失败；此时回车不会启动旧文件或打开网页。普通搜索不受影响。
- 结果按 Everything 自己的相关性顺序展示，排在 calc / quicklink / qr 之下、普通程序之上。

## 2. 探测与调用

`src-tauri/src/everything.rs`：

| 项 | 做法 |
| :--- | :--- |
| 找 `es.exe` | `%ProgramFiles%\Everything\es.exe`、`%ProgramFiles(x86)%\Everything\es.exe`、`%LOCALAPPDATA%\Everything\es.exe`、`%LOCALAPPDATA%\Programs\Everything\es.exe`、`PATH` 各目录；**进程内 `OnceLock` 缓存**，一次会话只找一次 |
| 调用 | `Command::new(exe)` 以 `-json -size -date-modified -n 64` 和一个独立查询参数启动，**参数数组、不经 shell**；以 `-` 开头的搜索词直接拒绝（ES 1.1 不支持 `--` 分隔） |
| 超时 | 1 秒；进程运行期间排空 stdout，超过 16 MiB 或超时则返回错误并回收直接子进程 |
| 输出 | `Ok(None)` = 本机不可用（无 `es.exe`）；`Err` = 调用失败/超时/解析失败；`Ok(Some(hits))` = 结果（可为空数组） |
| JSON 字段 | ES 1.1 的 `-json` 每条只有 `filename`（完整路径）；`size`、`date_modified`（**FILETIME**，100ns since 1601 → Unix 毫秒）需带 `-size -date-modified` 才有，可缺省为 0 |

IPC：

```rust
#[tauri::command] pub fn everything_search(query: String) -> Result<Option<Vec<FileHit>>, String>;
#[tauri::command] pub fn open_file(app: AppHandle, path: String) -> Result<(), String>;
```

`open_file`：路径不存在或为文件夹时报错；否则 `tauri_plugin_opener::open_path` 用默认程序打开并 `shell::hide_window`。

## 3. 前端接入

- `App.tsx`：`FILE_PREFIX = /^f\s+(.*)$/is` 单独解析（**不接进 `matchPrefix`**，不改写 `searchText`）；命中时不构造 quicklink；结果通过 `RowSources.files` 进 `mergeRows`；`fileSearch.ts` 对可见查询防抖 200ms，通过请求身份丢弃过期结果（包括同一词再次输入）。
- `commands.ts`：`ListRow` 加 `{ type: "file"; hit: FileHit }`、`rowDomId` 返回 `result-file-<encodeURIComponent(path)>`、`TYPE_ORDER.file = 2`、`mergeRows` 推 file 行（score 2）。
- `ResultList.tsx`：`FileRow`（文件图标 + 高亮文件名 + 目录 + 「文件」标签）。
- `types.ts` / `api.ts`：`FileHit` 类型、`everythingSearch` / `openFile` 封装。

## 4. 验证

- Rust：`cargo test` 85 passed（`everything::tests` 4 项：路径拼接与可选字段、空/BOM 输出、非数组/坏 JSON、`MAX_HITS` 上限）。
- 前端：`npm test` 52 passed（新增 `mergeRows` 的 file 行排序与不与 quicklink 互斥的用例）。
- 构建：`npm run build` 通过。
- 端到端：2026-12-15 已在本机验证 `es.exe`（官方 ES 1.1.1.40 x64，放于 `%LOCALAPPDATA%\Programs\Everything\es.exe`）实际输出格式与查询结果；`Program Files (x86)\Everything\` 目录当前用户无写权限，未放那里。

## 5. 不做

Everything 的 IPC / 窗口消息实时增量、常驻进程、读 `Everything.db`、设置页开关。

## 6. 豁免与性能（2026-12-15 追加）

**豁免**（避免 node_modules / 编译产物淹没结果）：

- 内置默认列表 `everything::DEFAULT_EXEMPT`：`
ode_modules\`、`	arget\`、`\.git\`、`\dist\`、`\.gradle\`、`\classes\`、`.class`、`\.obj\`、`in\`、`\obj\`（不区分大小写，路径包含即过滤）。
- 查询时 `es.exe` 多取 `MAX_HITS * 8` 条，Rust 侧 `is_exempt` 过滤后截到 8 条。
- 可在 设置 → 搜索 → 「Everything 搜索豁免」每行一条配置；`AppSettings.everythingExempt: Option<Vec<String>>`（`null` = 用内置默认）。

**性能**：

- `everything_search` 改为 `async` + `spawn_blocking`：`es.exe` 每次约 250ms，原先同步命令在 Tauri 主线程执行，会卡住整个界面；现在离开主线程。
- 超时从 2s 降到 1s（`es.exe` 正常 ~250ms）。
- 前端 `f ` 前缀查询防抖 200ms + 序号防竞态。
