# QuickLaunch 优化存档与执行记录 · 2026-12-17

基线：main / a008150 的工作树，含 32 个已修改、12 个未跟踪文件。改动前本机快照 `.git/quicklaunch-before-optimization-a008150.zip`（82 个 Git 管理或未忽略的源文件，逐文件比对通过，SHA-256 `ca89c6587883aa330b4714234ebdd90339e236a34d76116648295b0a8e8e8b0d`）。不含依赖、构建产物、用户数据或 Git 历史。需要还原时先解压到独立目录比较，不直接覆盖工作树。快照不随仓库分发。

## 执行顺序和验收

沿用 [README](../README.md) 的单机 Windows 11 交互；普通搜索不混入剪贴板、便签和技能。按上述优化建议分六阶段。每阶段先做可独立验证的改动，记录已完成和未完成，不把候选功能或推测的性能收益视为交付。真机验收用真实 Tauri / WebView2，不伪造 IPC，不自动启动 GUI。

1. **P0 数据与结果正确性（原清单 1–4）**：保护便签文本编辑键，明确删除意图；Everything 先豁免再取 8 条；校验在注册前，写入失败不切换热键和便签目录；防止导入、使用统计、前端保存互相覆盖。验收：`n 文字` 的 Ctrl+Backspace/Delete 不删便签，前八条全被过滤仍有后续结果；旧配置不能抹掉新增入口或使用次数，失败不假报成功。
2. **P1 性能**：剪贴板消除重复读取，事件更新、按需加载缩略图、限制原图缓存、串行持久化与定向清理；图标增量加载；搜索字段预处理、减少排序、长列表按需渲染；评估使用统计批量写入。验收：无变化不重复读图，变更后不显示失效缓存，搜索同分排序稳定。延迟落盘须先解决退出时丢数据问题。
3. **P1 搜索与交互（5–12）**：文件查询区分等待、失败、无结果及未安装，避免旧结果误开和子进程管道阻塞；改进多词快捷链接、排序与常用区键盘操作。验收：快速换词、清空、切换视图不串结果；`gh issue 123` 优先匹配完整入口；空输入与输入时的置顶规则一致。多屏、混合 DPI、快速隐显、中文 IME 和 Esc 层级留真实窗口复验。
4. **P1 存储（13–15）**：统一便携路径、原子写入、损坏保护、配置历史备份及恢复。验收：常规路径不变，便携设置不写入宿主常规目录，坏文件可保留，恢复前核验版本且不默认备份剪贴板。导入导出和跨目录迁移不能静默覆盖已有数据。
5. **P2 维护（16–18）**：按职责逐步抽离 App 的视图、搜索、键盘、窗口事件及 Rust 命令；保持 IPC 兼容；回归上述行为。验收：前端测试与构建、Rust 测试与发布检查、差异检查；真机项单列，不用历史结果代替。
6. **P2 可选扩展**：主题色、透明度、字体、原生 Acrylic/Mica、桌面折叠便签、AI 命令直达。按[功能扫描报告 §11](feature-scan-and-dev-plan.md#11-代码评审修复2026-12-12)保留 D.1–D.3 边界。新增外部调用、凭据、多窗口常驻或改变默认外观前单独确定需求；不自动发送内容。

## 候选功能池（保留原建议，不等同于已实施）

- 搜索：重新探测 Everything、类型筛选、时间/大小排序、打开所在目录和复制路径、结果数量；词频学习、时间衰减、别名、中英混搜、拼写容错、最近启动。
- 常用区：拖拽固定顺序、行列设置、多类型入口、Alt 数字直达、搜索时折叠。
- 剪贴板：批量操作、连续/纯文本粘贴、图片另存/拖出、收藏与来源筛选、重复统计、撤销、可选加密。
- 便签：草稿、历史/回收站、Markdown、标签、提醒、待办视图、剪贴板转便签（已有入口）；技能：收藏、频次、分类编辑、扫描目录、内容预览、来源、别名、增删检测。
- 窗口：跟随鼠标、位置记忆；扩展：OCR、翻译、窗口切换、模板变量、批量启动、单位/日期换算、节日动效。不引入账号、重型插件平台、自建全盘索引或常驻 Node。

## 验证边界

- 前端沿用 Vitest 公共行为：便签按键、搜索排序、快捷链接、文件结果有效性和缓存；不代表真实焦点和输入法。
- Rust 沿用 cargo test 公共行为：Everything 输出、配置存取/并发、剪贴板、路径和备份；不代表系统快捷键或实际外部进程环境。
- 真机另验：热键被占用、保存失败后旧键可用、双屏与侧边任务栏、Explorer 文件粘贴、便携重启交接、深浅色和键盘导航。

## 执行记录

已建立基线快照和分阶段清单。

**阶段一**：便签/剪贴板列表仅空查询、无修饰、非连发的 Del 可删，便签另需确认；Everything 先过滤再截断；主热键先预留、提交失败释放新键，便签目录提交后同步；配置版本检查、统计保留、导入与托盘原子更新。定向 Rust 27 项、便签 Vitest 5 项及 tsc 通过。真实全局热键及输入法未测。

**阶段二**：剪贴板列表读取、采集事件和手动操作按提交版本合并，迟到回执不会恢复已删除或清空的记录。缩略图按可见范围读取，原图仅在预览时读取，最多缓存一张；删除或换图后丢弃旧请求。历史串行落盘，成功后才清理归属明确的淘汰图片；旧记录可重建缩略图。入口图标增量读取，搜索复用预处理字段、合并时只排序一次，超过 40 行按需渲染。使用统计保留即时落盘，避免退出丢失。全量 Vitest 76 项、剪贴板 Rust 27 项、前端生产构建通过。未实测 WebView2 滚动、系统剪贴板或性能耗时。

**阶段三**：`f <词>` 等待当前查询 200ms 后检索，区分有结果、无结果、未安装和失败；换词、隐藏或打开面板后不再展示旧文件，也不会在等待时误开网页。查询期间持续读取子进程输出，超时回收直接子进程。快捷链接取最长完整名称或关键词，保留参数内部空白；启动页空输入时 `Alt+1` 至 `Alt+0` 按可见格位启动，常用区与列表不重复。全量 Vitest 90 项、生产构建通过；Everything 定向 Rust 11 项通过，1 个子进程辅助用例不单跑。未启动 GUI、未调用真实 `es.exe`，多屏混合 DPI、中文输入法和实际快捷键留真机验收。

**阶段四（✅ 完成，2026-12-18 11:45）**：`src-tauri/src/paths.rs` 接入 `main.rs` 与 `commands.rs`（`AppPaths` 统一常规/便携目录、可写探测，常规路径不变，便携模式下的 `app-settings.json`、`search-fallback.json`、`discovered.json` 与图标/日志都落在 exe 旁，不再写宿主 AppData；`DataInfo` 增加 `dataDir`）。`src-tauri/src/storage.rs` 的原子写入/损坏备份接入配置、便签、剪贴板与两个 sidecar 设置文件。`src-tauri/src/config/history.rs` 补齐 `ConfigBackup` / `ConfigBackups`（camelCase）与 `Store::restore`：每次结构编辑先校验并保留上一份原始字节，历史只保留最近 5 份，恢复要求 `expectedRevision` 与当前版本一致、候选配置先校验、提交的就是调用方检查过的候选而不重读备份文件；损坏文件在恢复/显式重置前经 `preserve_broken` 分别留档，`reset_broken` 仅对损坏文件生效；显式 reload 遇到同版本号的磁盘外部修改时提升内存版本号，旧草稿保存被拒绝。新增并注册 `list_config_backups` / `restore_config_backup` IPC，恢复成功后与 `save_config` 同样同步热键（先注册成功再提交，失败回滚）、直达热键、便签 Markdown 目录、剪贴板托盘勾选与历史开关。便签 Markdown 镜像不再覆盖非本应用为该便签创建的已有文件，改为保留原文件并在 `NotesView.markdownWarning` 提示，清理只删除文件名与 frontmatter `ql-id` 对应且便签已不存在的镜像文件。前端设置「数据」页在 `data_info` 返回前显示「正在读取数据位置」，`ConfigBackups` 列表/确认恢复接入。验证：`cargo test` 123 passed / 1 ignored；`npm test` 95 passed（20 文件）；`npm run build` 通过（71 modules）；`cargo check` 通过（仅 3 个既有 test 专用 helper 的 dead_code 警告）。真机未验收：便携实例隔离写入、真实备份恢复与热键交接、Markdown 冲突提示。

**阶段五（✅ 完成，2026-12-18 12:15）**：按职责抽离，IPC 命令名与签名不变，未改业务行为。
- **Rust 命令**：`src-tauri/src/commands.rs`（1520 行）拆为门面 + `src-tauri/src/commands/` 8 个子模块：`config_ipc`（配置、备份恢复、数据位置、便携重启）、`settings_ipc`（网页兜底、文件夹打开方式、Everything 豁免）、`clipboard_ipc`（剪贴板与语义动作）、`notes_ipc`、`files_ipc`（Everything）、`qr_ipc`、`launcher_ipc`（启动、图标、热键/窗口/开机启动、系统命令）、`skills_ipc`；`commands.rs` 用 `pub use` 保留原 `commands::*` 路径，`main.rs` 的 62 个 IPC 注册与前端调用零改动。共享辅助（`sync_clipboard_menu` / `publish_config` / `settings_root` / 扫描导入）留在门面，原有 5 项命令层测试仍留在 `commands::tests`。
- **前端视图**：从 `App.tsx` 抽出 `TopBar`（搜索框/钉住/设置）、`SearchBanners`（配置错误、警告、热键提示、便签预览、反馈、隐私暂停）、`SearchBody`（常用区 + 结果区/空态）、`StatusBar`（底部提示与计数）、`ActionMenu`（Ctrl+K 菜单）。
- **前端搜索**：`src/lib/launcherSearch.ts`（前缀正则、`matchPrefix`、`FILE_SEARCH_NOTICE`、`isWebUrl` / `isLocalPath`）与 `src/lib/searchRows.ts`（`buildLauncherRows`，含落入行排序、quicklink 优先、网页搜索兜底）；补 5 项内联单测（顺带修正两个此前无调用方的 `isWebUrl`/`isLocalPath` 正则转义错误）。
- **前端键盘**：`src/lib/launcherKeys.ts` 收拢 `handleLauncherKeyDown` / `handleClipKeyDown` / `handleNoteKeyDown` / `handleSkillKeyDown` / `handleActionMenuKey`，App 只保留传参包装。
- **前端窗口事件**：`src/lib/windowEvents.ts`（指针交互 `usePointerInteraction`、Esc 分层退出 `useEscapeToHide`、托盘/二次启动切视图 `useOpenViewEvents`、随之显示/隐藏重置 `useShowHideEvents`、配置变更/开机启动/导入完成/热键警告/视图高度/失焦保护钩子）与 `src/lib/feedback.ts`（瞬态反馈自动清除）。
- **规模**：`App.tsx` 2366 → 1712 行；仍保留状态、动作编排（`entryActions`/`clipActionsFor`/`noteActionsFor` 等）与剪贴板/便签/配置的加载动作，作为后续可继续拆分的部分。
- **回归**：`cargo test` 123 passed / 1 ignored；`cargo check --release` 通过（3 个既有 test 专用 helper 的 dead_code 警告）；`npm test` 99 passed（22 文件）；`npm run build` 通过（80 modules，JS 476.54 kB）；`git diff --check` 通过。真机项（键位/输入法/多屏/热键等）未做，不用历史结果代替。

**阶段六**：未开始（按第 14 行要求，主题材质/桌面折叠便签/AI 命令直达等需先单独确定需求）。
