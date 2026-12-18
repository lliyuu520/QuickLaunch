# QuickLaunch 开发计划

> 个人 Windows 快捷启动器。Rust + Tauri 2 后端，React + TypeScript + Vite 前端。
> 本文是当前进度、协作边界与后续工作的索引；产品需求边界以 `launcher-handoff.md` 为准。
> **历史计划**：主搜索聚合、Skills 字母分组等旧口径已被取代；现行交互见 [README](README.md)，最新进度和验收项见[功能扫描报告第 12 节](docs/feature-scan-and-dev-plan.md#12-2026-12-15-至-12-18-进展快照)。

## 0. 协作边界（先读这条）

`src-tauri/src/` 下同时有**两个并行会话**在开发：

| 范围 | 归属 | 文件 |
| --- | --- | --- |
| 启动器核心（搜索、入口、主题、快捷键、系统应用导入） | 本会话 | `launch.rs`、`shell.rs`、`discover.rs`、`commands.rs`、`config.rs`（除剪贴板字段）、`win.rs`（除截图/粘贴部分）、`src/App.tsx`、`src/components/*`、`src/lib/*` |
| 剪贴板历史 | **另一个会话** | `clipboard.rs`、`win_clip.rs`、`config.rs` 的 `ClipboardSettings`、`win.rs` 的截图/粘贴/前台窗口记录部分 |

规则：

- 不修改、不删除、不"顺手修"另一范围的代码；编译报错若来自对方文件，只记录不处理。
- `main.rs`、`Cargo.toml`、`capabilities/*.json` 是两边都会改的文件，动之前先看现状。
- 提交前跑 `cargo build`；若失败先确认报错来源。对方未完成的模块会让整个 crate 编译失败，此时**不要把"能编译"当作本会话的验收前提**。
- 2026-12-10 出现过一次误判：`clipboard.rs` / `win_clip.rs` 出现后我只看了 `src/` 列表，没意识到是并行会话的产物，已在下面记录。

## 1. 现状速览

| 项目 | 状态 |
| --- | --- |
| 技术栈 | Tauri 2.13 / Rust 1.94 / React 19 / Vite 7，无 Node 常驻运行时 |
| 核心后端 | `config.rs` 配置存储、`launch.rs` 启动与图标缓存、`shell.rs` 窗口/托盘/快捷键、`discover.rs` 系统应用扫描、`win.rs` Win32 集成、`win_clip.rs` 剪贴板/位图、`clipboard.rs` 剪贴板历史、`commands.rs` IPC |
| 测试 | Rust 60 项（配置、快捷键解析、主题读取、失焦隐藏判定、扫描过滤与去重、缓存、剪贴板去重/上限/敏感识别/忽略列表/损坏隔离、便签存储与片段、剪贴板语义动作），前端 vitest 40 项（搜索 + 剪贴板过滤/清洗/颜色/文件 + 命令聚合 + 便签工具 + 计算器 + 快捷链接 + 高亮 + 错误文本） |
| 构建 | 前端 `npm run build`、`cargo check` / `cargo test` 均通过（2026-12-11） |
| 交付物 | `src-tauri/target/release/quicklaunch.exe`；设置 `QL_PORTABLE=1` 时配置放在 exe 同目录 |

## 2. 已完成的能力

### 2.1 白天模式（跟随系统）

- `win.rs::apps_use_light_theme()` 读 `HKCU\...\Themes\Personalize\AppsUseLightTheme`，缺省按浅色。
- `commands.rs::system_theme` 返回 `"light"` / `"dark"`。
- `index.html` 首帧前用 `prefers-color-scheme` 预设 `data-theme`，避免白闪/黑闪。
- `src/lib/theme.ts`：启动时以注册表为准校正，监听系统配色变化，窗口可见时每 20s 复核（覆盖 WebView2 不转发主题变化的情况）。
- `styles.css`：浅色为基准变量，深色在 `[data-theme="dark"]` 覆盖；色值全部收口为变量（`--accent-line`、`--danger-soft`、`--on-accent`、`--shadow`、`--warn*`、`--scrollbar-*`）。
- 托盘图标随主题换色（浅色深蓝 `#1f6feb`，深色浅蓝 `#8ac4ff`）。
- 设置/编辑面板改成"内容区滚动 + 底部按钮固定"，按钮不再压住表单。

### 2.2 点击不误关闭（P0-1，已实机确认）

- 前端 `pointerdown` 起标记"交互中"，`pointerup` 后 500ms 清除（`set_interacting`）。
- Rust `should_hide_after_blur` 综合判断：可见、无焦点、前台非本进程、鼠标未按下、非交互中、面板未打开、距显示超过 400ms，全部成立才隐藏。
- 隐藏决策前以 80ms 间隔采样 3 次前台窗口，避免点击瞬间的前台抖动导致关闭。
- 单测覆盖各分支；真鼠标点击列表、管理按钮、编辑框均不关闭，切到其他应用仍会隐藏。
- 说明：PowerShell 模拟点击在这台机器上会触发第三方工具抢占前台，属于测试手段的限制，不作为验收标准。

### 2.3 快捷键（P0-2）

- `HotkeyState::apply` 先注册新键、成功后再注销旧键；失败时保留原键，并在错误信息里写明"仍使用原快捷键 xxx"。
- 启动时若配置的快捷键被占用，自动注册备用键 `Ctrl+Alt+Shift+Space` 保证可达，并通过 `launcher://hotkey-warning` 与 `hotkey_status` 在界面顶部提示。
- 设置页显示"当前生效"的快捷键；冲突时保留用户输入以便改正。
- `src/components/HotkeyRecorder.tsx`："按下录制"，按下组合键即生成加速器字符串，无需手写。
- 状态栏右侧显示"`Ctrl+Alt+Space 呼出 · N 个入口`"，点击即可进入设置（此前设置入口只有一个不显眼的菜单图标，用户反馈"找不到快捷键设置入口"后补上）。

### 2.4 自动带入系统应用

参考 PowerToys Run、Flow Launcher、ZTools、uTools、Raycast 的共性做法：首次启动后台扫描、扫完即可搜，不做"勾选导入"向导。

- 启动即扫描：`main.rs` 在窗口创建后起后台线程调用 `commands::auto_import`，完成后发 `launcher://entries-imported`，前端自动刷新。
- 数据源（`discover.rs`）：用户/系统开始菜单整树（含根级 `.lnk`）、桌面与公共桌面（只扫一层）、注册表 `App Paths`（HKLM/HKCU）、Store 应用（`shell:AppsFolder`）。**不扫 PATH**：system32 全是噪音，开始菜单已覆盖日常应用。
- 快捷方式解析：`.lnk` 用 `windows` crate 的 `IShellLinkW` 取目标，`.url` 读 `URL=` 行。
- 缓存：`app_local_data_dir/discovered.json`，带 `CACHE_VERSION`；**修改扫描规则时必须递增该版本号**，否则旧缓存会让新过滤规则失效（曾因此多导入 300+ 条 system32 程序）。
- 过滤：名称噪声词（卸载/帮助/手册/网站/许可证/更新）、SDK 样例与文档快捷方式、Windows 目录与 `Program Files\Windows *` 旧组件、`WindowsApps` 内部程序、更新器/安装器可执行文件。
- 环境变量：目标里的 `%windir%` 等先展开再过滤。
- 去重：小写「名称 + 目标路径」；与已有配置比对只看目标路径，避免覆盖用户手动改过的名字。
- 补充入口：设置页与空状态保留"重新扫描"，用于新装程序后补捞。

实机结果（便携隔离实例）：约 144 条，覆盖 Chrome、VS Code、Apifox、Docker Desktop、微信、终端、计算器等；仍有个别 Office/联想辅助组件（`msoadfsb`、`tvsu`、`unopkg`）未过滤干净，见 P1-4。

### 2.5 剪贴板历史（实现完成，待实机验收）

参考 PowerToys、Ditto、Raycast、uTools、ZTools 的共性做法取舍：

- **记录**：后台线程每 150ms 读一次 `GetClipboardSequenceNumber`，变了才等 180ms 后读内容；启动时补录一次当前剪贴板。只保留纯文本（≤20 万字，富文本格式丢弃）与位图（≤3200 万像素，PNG 存盘）。文本按折叠行尾/首尾空白比对去重，图片按像素哈希去重；重复内容提到最前面并保留固定状态。
- **隐私**：设置里「不记录这些程序」按 exe 名忽略（默认 1Password、KeePass）；`password:`、`api_key`、`BEGIN PRIVATE KEY` 等标记，以及"24 位以上、含大小写与数字、无空格"的串不记录；资源管理器复制文件只记录路径文字。数据目录写 `README.txt` 说明存了什么、存在哪。
- **存储**：`app_local_data_dir/clipboard.json` + `clipboard-images/`（便携模式在 exe 旁 `data/`），与配置目录分开，`launcher.json` 损坏不影响历史；历史文件自身损坏时另存为 `clipboard.broken-*.json` 后从空白开始。
- **交互**：顶部「启动 / 剪贴板」切换（`Tab` 进入剪贴板）；设置/托盘可把「呼出时显示剪贴板历史」设为默认，托盘另有「剪贴板历史」「记录剪贴板历史」入口。列表 `↑↓` 选择，`Enter` 复制（可设为直接粘贴），`Ctrl+Enter` 总是粘回原窗口，`Ctrl+C` 复制，`Ctrl+P` 固定，`Delete` 删除，`Ctrl+1..4` 筛选全部/文本/图片/已固定，输入即按文本搜索，双击直接粘贴。回填/粘贴期间后端暂停记录（3 秒后自动解除），避免把写进剪贴板的内容再记一次。
- **设置**：启用、记录开关、默认视图、回车行为、保存条数（50/100/200/500，固定项不计数）、忽略程序、数据位置、清空历史。

实机验收清单：
1. 在记事本/浏览器复制几段文字与一次截图 → 呼出后 `Tab` 能看到，顺序与来源正确；
2. 选中旧内容按 `Enter`，去任意输入框 `Ctrl+V`；
3. `Ctrl+Enter` 直接回到原窗口并粘贴；
4. 在 KeePass 里复制 → 不应出现；
5. 关闭记录后复制 → 不再新增；重新开启立即补录；
6. 把 `clipboard.json` 改坏后重启 → 从空白开始且原文件变成 `.broken`。

未验证：截图工具是否真的会留下位图（主流版本会，但未实测）；`SendInput` 在管理员权限窗口中会被 UIPI 拦截，此时只能"复制"、不能自动粘贴。

### 2.6 AI / MCP 预留（只记录，不实现）

用户 2026-12-10 决定：AI/MCP 能力先记录、暂不深入；长期方向是启动器内部可调用模型，而非仅作为工具被外部调用。

- **不做插件体系**：AI 作为内置命令路径（自然语言 → 候选入口），不引入插件 SDK、第三方运行时或 MCP server 常驻进程。
- **不绕过既有边界**：AI 触发的打开必须走 `launch_entry`，只允许打开已登记入口，参数按数组传递，不拼接 shell 字符串。
- **凭据与网络**：模型调用需用户自备 API Key，与配置目录隔离（不写入 `launcher.json`），默认关闭；无 Key 时现有功能不受影响。
- **性能约束不变**：常驻只保留宿主 + 一个 WebView，模型调用仅显式触发时发起。
- **协议预留点**：如需对外暴露能力，复用 `commands.rs` 的 IPC 语义（列表 / 搜索 / 打开），以本地回环 HTTP 或 stdio 适配层外挂。
- **未决问题**：模型供应商、是否本地模型、候选结果如何确认、是否需要审计日志。

### 2.7 快捷便签（2026-12-11 新增）

- **存储**：`src-tauri/src/notes.rs`，`app_local_data_dir/notes.json`（便携模式 `data/`），`schemaVersion=1`，原子写 + 损坏自动移出 `notes.broken-*.json`；置顶优先、按 `updatedAt` 倒序。
- **可选 Markdown 镜像**：设置「便签」页选一个文件夹后，每条便签同时写成 `<标题> (<id>).md`（YAML frontmatter 带 `ql-id`），删除便签时一并删除；`notes.json` 仍是唯一数据源。失败只记日志。
- **片段**：`{date}` / `{time}` / `{clipboard}` 在「复制」「粘贴」时展开（一次展开，不会二次替换）；存储的是原始模板。
- **待办**：`- [ ]` / `- [x]`（也认 `*`、`1.`），列表显示未完成数，预览与编辑器里可勾选（`toggle_note_checkbox`）。
- **入口**：搜索框 `n ` 秒记（回车保存）、列表内置「快捷便签」行、顶栏「便签」页签、`Tab` 循环 启动→剪贴板→便签、`Ctrl+N` 新建、托盘「快捷便签」、剪贴板行「存为便签」（Ctrl+N）。
- **交互**：`↑↓` 选择，`Enter` 粘贴到原窗口，`Ctrl+Enter` 复制（展开片段），`Space` 预览（可勾待办），`E` 编辑，`Ctrl+P` 置顶，`Del` 删除，`Ctrl+K` 更多操作；编辑器 500ms 防抖自动保存，编辑期间不清空。
- **测试**：Rust `notes::tests`（片段展开、待办切换、排序、存储往返、损坏保护、Markdown 镜像、空内容不存）；前端 `src/lib/notes.ts` 内联 vitest。

### 2.9 复检止血（2026-12-11 15:55）

- `win_clip.rs`：写剪贴板只 `EmptyClipboard()` 一次，图片同时带 `CF_DIB` 与 `PNG`；`GlobalLock` 失败时释放句柄。
- 剪贴板两种静音分开：粘贴回填 3 秒自动恢复（`hide_window` 会恢复）；用户「暂停记录 5 分钟」独立计时（`set_clipboard_privacy_pause`），关窗不取消，界面显示剩余时间并可立即恢复。
- 便签编辑器勾选待办即时回显，且不会因回显多写一次。

### 2.8 跨模块搜索、二级动作与系统命令（2026-12-11 新增）

- **统一列表**：启动项、内置命令（剪贴板历史 / 快捷便签）、便签、系统命令在同一列表排序：内置与系统命令在前，便签次之，程序按原打分。
- **前缀**：`n ` 搜索/秒记便签，`c ` 跳到剪贴板并带上搜索词。
- **搜索升级**（`search.ts`）：多词任意顺序 AND、检索可执行文件名/URL 域名、拼音全拼/首字母提升到 1.4 档、同义词输入（非相邻字母）兜底到 1.2 档；便签同样支持拼音。
- **剪贴板语义动作**：`commands::actions_for_text` 识别 URL、现存本地路径、JSON，`Ctrl+K` 里出现「在浏览器打开链接 / 打开文件夹 / 复制格式化 JSON / 纯文本粘贴（合并换行）」；执行走新命令 `open_clip_target`，前端不拼路径。
- **启动项二级动作**：以管理员运行（`ShellExecuteW runas`）、打开所在位置（`explorer /select,`）、复制路径、存为便签、编辑。
- **系统命令**（`sys_cmd.rs`，固定 id 白名单）：锁屏、任务管理器、清空回收站、环境变量、设备管理器、控制面板、网络连接、打印机；睡眠/注销/关机/重启需先输入才出现且二次确认。
- **剪贴板增强**：图片「复制」回写 DIB（不再报错）、读取剪贴板 `PNG` 格式（截图工具只放 PNG 时也能记录）、写剪贴板补 `GlobalUnlock`、置顶项真正排最前、来源应用可搜、检测到长文本点击/`Space` 展开、隐私暂停 5 分钟。
- **重扫**：设置「常规」页「重新扫描」调用 `rescan_entries` 强制绕过缓存；噪声过滤补 `msoadfsb`/`tvsu`/`unopkg`（`CACHE_VERSION` 升到 3）。

### 2.10 搜索工具与 Skills 速查（2026-12-11 16:40）

- **内联计算器**（`src/lib/calculator.ts`）：搜索框里输入算式（`128*24`、`(1+2)*3`、`50%`、`200*15%`、unary `-5+8`、`0xff`、`0b1010`）或 10/13 位时间戳，列表首行直出结果（含十六进制/二进制换算、时间戳转为本地时间与“N 前/后”），回车复制；纯数字、普通文字不触发。
- **Quicklinks**（`src/lib/quicklinks.ts`）：任何网址/程序入口的目标里写 `{query}` 即成为快捷链接；“<入口名或关键词> <内容>”回车时把内容 URL 编码后填进目标，顶部一行确认；需两段输入，单词单独输入不打扰。`n ` / `s ` / `c ` 前缀优先。
- **网页搜索兜底**（`commands.rs`）：默认关闭，设置“搜索”页开启后选 Bing/Google/百度/DuckDuckGo/自定义模板；主列表没有任何实质结果时出现“用网页搜索「…」”，配置存 `search-fallback.json`（不改 launcher.json）。直接粘贴 `http(s)://` 网址回车直接打开；形似本地路径的输入走“打开所在位置”。
- **Skills 速查**（`src-tauri/src/skills.rs` + `SkillsBoard.tsx`）：扫描 `~/.agents/skills`、`~/.zcode/skills` 的 `<name>/SKILL.md` 与 `<plugin>/skills/<name>/SKILL.md`，解析 frontmatter `name`/`description`（折叠多行、截到首句 160 字内），300 秒缓存 + 手动刷新；顶栏第四个页签、托盘「Skills 速查」、`s ` 前缀；A–F/G–M/N–T/U–Z/其他分组、紧凑/详细切换；Enter 复制 `/name`，Ctrl+Enter 直接粘贴（新命令 `paste_text`），O 打开 SKILL.md，双击粘贴；主搜索也按名称/描述/拼音命中技能。
- 验证：`cargo test` **54 项**、`vitest` **32 项**、`npm run build` 通过；浅/深色无头截图 `.tmp-preview/skills-*.png`、`calc-light.png`、`quicklink-light.png`、`web-search-light.png`。实机未验收。

### 2.11 Phase C 剪贴板与搜索打磨（2026-12-11 17:40）

- **文件复制（CF_HDROP）**：`win_clip::read_files` 读资源管理器复制的文件/文件夹列表，`ClipItem.files` 保存路径；行上显示「报表.xlsx 等 2 个 · 2 个文件」与文件夹图标（`win_clip::read_files` → `ClipItem.files`），复制回剪贴板时同时写 CF_HDROP + 文本（`write_files`），`Ctrl+K` 多一个「打开所在位置」；去重按路径列表（大小写不敏感），与同文本的纯文本复制分开计。
- **按天自动过期**：`ClipboardSettings.retention_days`（0 永不 / 7 / 30 / 90 天），`prune_with_age` 在每次新增时清掉过期的未固定项，固定项始终保留；设置页「保留天数」下拉。
- **颜色与时间戳**：纯 `#rgb`/`#rrggbb`/`#rrggbbaa`/`rgb(…)` 的文本在行首显示色块，`Ctrl+K` 可「复制颜色 #1F6FEB(rgb(31, 111, 235))」；10/13 位时间戳可「复制时间 2025-12-06 14:13:20」。
- **多词高亮**：`Highlight` 改为按词逐段高亮（大小写不敏感、重叠不重复），名称靠关键词命中时显示「关键词 xxx」徽标。
- **主列表聚合剪贴板**：输入 ≥2 个字符后，匹配的文本剪贴条目以「剪贴板」行附在结果下方，回车即复制；图片和文件条目不进聚合。
- 验证：`cargo test` **58 项**、`vitest` **36 项**、`npm run build` 通过；截图为 `.tmp-preview/clip-light-clip-colour.png`、`clip-light-clip-aggregate.png`。实机（Explorer 复制文件、粘贴回文件夹）未验收。

### 2.12 真机验收与发布准备（2026-12-12）

在用户电脑空闲时用 **debug 构建 + DevTools 协议**驱动真实窗口（不伪造 IPC），并完成安装包验收：

- **可调试的真实窗口**：进程环境里设 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=<端口>` 后，任何构建都能用 DevTools 协议查看真实窗口（DOM/点击/截图）。临时加过的 `QL_DEBUG_URL` 开关与页面桥已全部移除，验收只用真实 IPC。
- **验收结果（便携实例，实际剪贴板）**：文本/颜色/JSON/时间戳/文件/图片 7 类内容全部入历史；`password:` 与 24 位随机串被过滤；最大内存增长约 1 MB；颜色行显示色块；复制回写的真实剪贴板内容正确；`128*24+0xff` 计算器、技能页（47 个、分组计数）、搜索聚合、设置 6 个页签均正常；浅/深色跟随在约 20 秒内生效（WebView2 没有推送主题事件时的轮询兜底）。
- **安装包**：`installMode: currentUser`，中文/英文安装界面；静默安装 → 注册了卸载项、程序文件在 `%LOCALAPPDATA%` 下的安装目录；启动后读到 42 条真实剪贴板、150 个入口；静默卸载 → 卸载项清除、程序目录删除、用户数据保留（符合 NSIS 约定）。
- **便携模式修复**：便携根目录若不可写会自动退回 AppData 并在「数据」页提示；「数据」页新增位置说明、便携/安装冲突警告与「重启应用」；安装目录下误设 `QL_PORTABLE=1` 会因并发冲突启动失败并在 8 秒内退出，数据页会提示。
- **启动健壮性**：setup 改为在独立线程执行并捕获 panic（release 为 `panic = "abort"`），初始化失败只记日志、应用继续运行。
- **性能**：图片哈希按 8 字节批量计算（与逐字节 FNV-1a 等价，含单测）；只有剪贴板里真有图片时才解码；扫描缓存写入时间戳，超过 6 小时的缓存在启动时后台重扫一次。
- **文档**：新增根目录 `README.md`（构建、快捷键、数据位置、已知限制、调试方式）。

验证：`cargo test` **60 项**、`npm test` **36 项**、`npm run build`、NSIS 安装/启动/卸载均已实测。

### 2.13 真机验收补充（2026-12-12 中午）

- **DevTools 接法**：`npm run tauri build -- --debug` 产出的 debug 二进制虽然带调试符号，但 Tauri 用 `build.rs` 在编译期写死了 `devUrl`（默认 `http://localhost:1420`），所以它加载的是 Vite 开发服务器而不是 `dist/`。真机验收用 release 二进制并设 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=<端口>`；要驱动 debug 构建则先起 `npx vite --port 1420`。
- **实测通过**：7 类剪贴板内容（文本/颜色/JSON/时间戳/文件/图片/长文本）；`password:` 与 24 位随机串被过滤；颜色色块；复制回写；计算器首行；技能 47 个与分组计数；设置 6 个页签（快捷键/剪贴板/便签/搜索/数据/常规）；浅深色跟随（约 20 秒内）；安装包装/卸。
- **未能在真机复现的问题**：用 CDP 点击“新建便签”后偶尔出现 `TypeError: Converting circular structure to JSON … HTMLButtonElement` 的横幅，并伴随列表视图。已排除 bridge、IPC 包装、笔记 IPC（`notes_view`/`capture_note`/`delete_note` 均正常）；直接调用 React 的 `onClick` 属性可以正常打开编辑器。怀疑是 CDP 合成点击与失焦保护交互，留给用户用真实鼠标复验。
- **启动隔离**：setup 改为独立线程 + `catch_unwind`，初始化失败只写日志。

### 2.14 C.4 独立直达热键与错误提示收敛（2026-12-12 下午）

- **直达热键**（`config.rs::DirectHotkeys` + `shell.rs::HotkeyState`）：`launcher.json` 新增 `directHotkeys: { history, notes, skills }`，留空即不注册；默认全关，主快捷键不变。
  - 注册：`sync_directs` 按槽位比对，新组合注册成功后才注销旧的；与主键、备用键或另一槽位重复时跳过并给出提示；格式错误在保存前拒绝（不发请求给操作系统）。
  - 触发：`on_hotkey_event` 先认主键/备用键，再认直达键；直达键与托盘同名项走同一个 `open_view`（窗口已开则切到该视图，未开则带视图显示），托盘三处重复分支一并合并进 `open_view`。
  - 保存：`save_config` 保存后统一 `sync_directs`；注册失败（被别的程序占用）只发 `launcher://hotkey-warning`，不影响其余设置保存。
  - 设置页「快捷键」新增「直达快捷键（可选，默认关闭）」三行，录制器与输入框都可改，逐行「清空」+ 统一「保存直达快捷键」。
- **错误提示收敛**（`src/lib/errors.ts`）：原先 27 处 `String(error)` 在非 IPC 错误（如传成 DOM 事件、循环引用对象）时显示 `[object Object]` 或 `TypeError: Converting circular structure to JSON`。改为 `errorText()`：字符串原样、`Error` 取 `message`、DOM 事件显示「操作失败（事件：类型）」、其余落到「操作失败」。
- **IPC 错误统一成 `Error`**（`api.ts::call`）：Tauri 命令失败时以字符串 reject，控制台每条都刷 “This is not an Error instance” 警告；`call()` 把它包成 `Error`（保留原文），调用方与 `errorText` 都不受影响。

验证：`cargo test` **60 项**、`npm test` **40 项**、`npm run build`、`cargo build` 通过；设置页直达快捷键区块浅/深色无头截图 `.tmp-preview/direct-hotkeys-full-{light,dark}.png`（600×420 下三行不溢出）。真机注册/触发未验收。

## 3. 待办

### P0

| 编号 | 事项 | 现状 | 验收 |
| --- | --- | --- | --- |
| P0-1 | 点击窗口内按钮误关闭 | 已完成，实机确认 | 点击列表/按钮/表单控件不关闭；切到其他应用仍隐藏 |
| P0-2 | 快捷键冲突提示 | 代码完成，冲突场景只做了静态验证 | 占用一个组合键后把配置改成它 → 顶部黄条提示 + 设置页保留原键 |
| P0-3 | 多屏 / 高 DPI | 未做 | 双屏 + 125%/150% 下窗口居中且不出屏 |

### P1

| 编号 | 事项 | 验收 |
| --- | --- | --- |
| P1-1 | 添加/编辑/导入面板视觉验收（浅色、深色各一遍） | 同一视觉语言，无溢出、无错位 |
| P1-2 | 空状态与错误态补齐（图标失败、目标失效、打开失败、配置损坏） | 每种状态都有可读提示且可继续操作 |
| P1-3 | 中文 IME 实测 | 拼音组合输入时回车不触发启动，候选框不遮挡结果 |
| P1-4 | 辅助组件过滤补全（`msoadfsb`、`tvsu`、`unopkg` 等） | 导入结果里不再出现非用户可启动项 |

### P2

| 编号 | 事项 | 验收 |
| --- | --- | --- |
| P2-1 | NSIS 安装包 | `npx tauri build --bundles nsis` 产物可安装/卸载，开始菜单与托盘正常 |
| P2-2 | README | 构建命令、配置路径、日志、便携模式、已知限制 |
| ~~P2-3~~ | 内存与延迟测量 | 用户 2026-12-10 明确不做 |

## 4. 工作方式约定

- 白天（用户上班）：只做代码、单测、静态检查与后台构建；不启动 GUI、不移动鼠标、不抢焦点。
- 需要看界面时用无头浏览器（`vite preview` 本地服务 + Playwright 注入假 IPC，headless Edge 截图），不弹真窗口。
- 实机验收集中到用户空闲时进行，由用户操作。
- 每轮收尾给出：改动内容、已验证项、未验证项及原因。

## 5. 关键文件

| 路径 | 职责 |
| --- | --- |
| `src-tauri/src/config.rs` | 版本化 JSON 配置、原子写入、损坏保护、使用统计（剪贴板字段属另一会话） |
| `src-tauri/src/launch.rs` | 程序/文件夹/文件/网址启动（含 Store 应用 AUMID）、图标提取与缓存 |
| `src-tauri/src/discover.rs` | 系统应用扫描、过滤、去重、缓存、并入配置 |
| `src-tauri/src/shell.rs` | 单实例、托盘、快捷键状态机、窗口显示/隐藏/定位、失焦判定 |
| `src-tauri/src/win.rs` | 互斥体、注册表（开机启动、主题）、图标提取、前台窗口判断（剪贴板相关属另一会话） |
| `src-tauri/src/commands.rs` | 前端 IPC 接口 |
| `src/App.tsx` | 主界面状态机（搜索 / 设置 / 编辑 / 导入）与键盘交互 |
| `src/components/HotkeyRecorder.tsx` | 快捷键录制器 |
| `src/components/Discovery.tsx` | 系统导入面板 |
| `src/lib/search.ts` | 匹配与排序（含内联单测） |
| `src/lib/theme.ts` | 主题同步 |
| `src-tauri/src/notes.rs` | 便签存储、片段展开、待办切换、Markdown 镜像 |
| `src-tauri/src/sys_cmd.rs` | 内置 Windows 系统命令（固定 id 白名单） |
| `src/lib/commands.ts` | 统一列表行（内置命令 / 便签 / 系统命令 / 入口）与打分 |
| `src/lib/notes.ts` | 便签标题/预览/待办解析/过滤（含内联单测） |
