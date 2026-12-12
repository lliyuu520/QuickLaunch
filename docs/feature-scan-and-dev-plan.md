# QuickLaunch 功能扫描报告与开发计划

> **文档性质**：代码复检 + 竞品扬长避短选型 + 分阶段开发计划。  
> **最新复检与修复时间**：2026-12-11 16:23（Phase A 与 Phase A' 全部 Bug 及 Serde 契约问题已清零，Rust 48/48 + Vitest 23/23 全绿）  
> **技术栈**：Tauri 2.13 + Rust (edition 2021) + React 19 + TypeScript 5.9 + Vite 7（纯原生宿主 + WebView2，无 Node 常驻运行时）  
> **目标能力**：① 快速启动 ② 剪贴板历史 ③ 搜索 ④ 快捷便签（含 Skills 速查便签）（扩展规划：⑤ 个性化主题与材质系统 ⑥ AI / Agent 快捷执行，如 `agy xxxx`）  
> **长期约束**：面向现代中高配 Windows 11 主机（**不考虑低配电脑与老旧系统降级兼容**，原生亚克力/云母/毛玻璃、节日氛围动效、完整拼音词库与多窗体验直接拉满）；不做重型插件平台与自研全盘索引；不引入 Node 常驻运行时；纯本地无账号绑定；AI 能力按需触发、凭据隔离、参数数组安全执行。

---

## 0. 目标运行环境（本机配置基线）

| 项目 | 本机实测配置 | 对开发的直接指导意义 |
| :--- | :--- | :--- |
| **操作系统** | Windows 11 26H2（Build `26300.10248`，x64） | 远高于 Win11 22H2（22621），原生完整支持 `DwmSetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE)` 的 **Mica / Acrylic / Tabbed** 材质，无需写 Win10 历史降级兼容 |
| **处理器** | AMD Ryzen 7 5800H（8 核 16 线程） | 后端并发图标提取、全量系统扫描、前端全词库拼音检索与模糊匹配均无算力瓶颈 |
| **物理内存** | **64 GB**（实测可用 63.9 GB） | 可放心支持高剪贴板历史上限、高质量图片缓存与 Tauri 2 多窗桌面悬浮便签 |
| **显卡** | NVIDIA GeForce RTX 3060 Laptop GPU + AMD Radeon Graphics | GPU 硬件合成充裕，支持高质感毛玻璃（`backdrop-filter`）、亚克力透明与节日丝滑粒子微动效 |
| **屏幕与 DPI** | 2560 × 1600，**150% 缩放（144 DPI）**，逻辑区 `1707×1067` / 工作区 `1659×1067`（含 48px 侧边停靠栏） | 须重点保证 150% 高 DPI 清晰度、非对称工作区（`work_area`）居中不偏位与外接副屏兼容 |
| **开发工具链** | Rust `1.94.0` · Node `v24.22.2`（仅构建期使用） | 满足 Tauri 2.13 与前端 React 19 / Vite 7 构建要求 |

---

## 1. 四大核心功能现状总览（16:23 清零快照）

| 功能模块 | 当前状态 | 估算完成度 | 编译与测试实测状态 | 已落地核心能力（代码事实） | 剩余未完成功能（无已知阻断 Bug） |
| :--- | :--- | :---: | :--- | :--- | :--- |
| **① 快速启动** | **核心完成**（0 已知 Bug） | ~96% | Rust 48/48 通过；前端 build 通过 | 4 类入口管理与启动、Store 应用 COM `IApplicationActivationManager` 启动、图标缓存、系统自动扫描 + 强制重扫（`rescan_entries`，`CACHE_VERSION=3` 已过滤 `msoadfsb`/`tvsu`/`unopkg`）、全局热键与冲突降级、失焦防误关、托盘菜单全功能 + 开机启动双向同步、`Ctrl+K` 二级动作（管理员运行/打开目录/存为便签）、12 个内置 Windows 系统命令、`PickedPath` camelCase 契约已修复 | 1. **Quicklinks 带参模板**（`gh {query}`）与原始路径/URL 直达；<br>2. 待实机验收：150% DPI / 多屏 / IME / 浅深色走查、NSIS 安装包与 `README.md` |
| **② 剪贴板历史** | **核心完成**（0 已知 Bug） | ~94% | Rust 单测全绿（含隐私暂停与 Serde 契约单测）；`vitest` `clips.ts` 7/7 通过 | 文本/图片（优先 `"PNG"` + `CF_DIB`）采集、图片回写双格式共存（`CF_DIB` + `PNG` 单次 `EmptyClipboard`）、隐私暂停 5 分钟与 3s 粘贴静音分离且 `ClipboardView.privacyRemaining` camelCase 契约已对齐、独立 `clipboard.json` + PNG 持久化与损坏保护、置顶优先排序、忽略应用与敏感密钥过滤、`Settings` 4 标签页完整接线、`Overlay` 全文/大图预览、`Ctrl+K` 语义动作（打开链接/打开目录/格式化 JSON/纯文本合并换行/存为便签）、来源应用搜索 | 未实现：`CF_HDROP` 文件复制、颜色/时间戳语义识别、按天自动过期、独立直达热键、多条合并粘贴 |
| **③ 搜索** | **大幅升级完成**（中文拼音/模糊/统一排序已落地） | ~85% | `vitest` `search.ts` 9/9、`commands.ts` 3/3 通过 | 11 档分层打分（名称精确/前缀/多词 AND/可执行文件名与 URL 域名/中文拼音全拼与首字母 `pinyin-data.json`/模糊子序列/包含 + 关键词）、取消 8 条截断、`mergeRows` 统一融合内置入口/系统命令/便签/程序、`c `/`n ` 前缀路由、剪贴板支持按来源应用搜 | 1. **内联零延迟计算器与进制/时间戳换算**；<br>2. **Quicklinks / 网页搜索兜底**；<br>3. 主搜索框暂未直接聚合剪贴板明细条目（需输 `c ` 或点入口）；关键词/模糊命中未做多段高亮提示 |
| **④ 快捷便签** | **自由便签 MVP 已完整落地**（0 已知 Bug；Skills 速查待开发） | ~80% | Rust `notes::tests` 6/6 通过；`vitest` `notes.ts` 4/4 通过 | 独立 `notes.rs` + `notes.json` 原子存储与损坏保护、9 个便签 IPC、`NoteList` / `NoteEditor`（500ms 防抖自动保存 + 失焦防丢保护 + 待办勾选先 flush 草稿再即时回显）、`Overlay` 阅读与待办勾选、`n <内容>` 1 秒捕获、剪贴板一键“存为便签”、`- [ ]` 待办、`{date}`/`{time}`/`{clipboard}` 单遍片段展开、可选 **Markdown 文件夹同步导出**（带 Frontmatter，兼容 Obsidian/OneDrive/Git） | 1. **Skills 速查便签**（融合 `skills_note.pyw`）；<br>2. **桌面可折叠悬浮便签窗** |
| **⑤ 主题材质 / ⑥ AI 直达** | **规划中（未开始）** | 0% | — | 现有基础 `light`/`dark` 跟随系统 + 全 CSS 变量体系（`main.rs:219` 仍 `.transparent(false)`） | 主题与 Win11 原生材质（亚克力/云母/毛玻璃/透明 + 圣诞/万圣/春节皮肤）、`agy xxxx` AI CLI 快捷直达、远期内置 AI 均待开发 |

### 16:23 实测验证基线（全部通过）

| 检查命令 | 09:25 首轮 | 15:41 复检 | 16:10 复检 | **16:23 修复后** | 实测明细 |
| :--- | :---: | :---: | :---: | :---: | :--- |
| `cargo test --manifest-path src-tauri/Cargo.toml` | 编译失败 | 46 passed | 47 passed | **✅ 48 passed, 0 failed** | 新增 `commands::tests::ipc_views_serialize_camel_case_fields` |
| `npm run build`（`tsc --noEmit && vite build`） | 通过 | 通过 | 通过 | **✅ 通过** | 56 modules，TypeScript 严格模式 0 error，产物 `414.57 kB` |
| `npm test`（`vitest run`） | 12 passed | 23 passed | 23 passed | **✅ 23 passed, 0 failed** | `clips.ts` 7 + `notes.ts` 4 + `commands.ts` 3 + `search.ts` 9 |

---

## 2. 复检关键代码发现（逐模块核对）

### 2.1 已关闭问题确认（含 Phase A & Phase A' 全部修复）
- ✅ **Store 应用启动死代码已修**（`src-tauri/src/launch.rs:89-152`）：COM `IApplicationActivationManager::ActivateApplication`。
- ✅ **托盘右键菜单已补齐**（`src-tauri/src/shell.rs:33-99, 544-573`）：`MENU_OPEN` / `MENU_AUTOSTART` / `MENU_QUIT` / `MENU_NOTES`。
- ✅ **B-01（`win_clip.rs` 图片双格式写入）已修**：单次 `EmptyClipboard()` + `put_block` 双写 `CF_DIB` & `PNG`，`alloc_block` 锁失败释放句柄。
- ✅ **B-02 + S-01（剪贴板 5 分钟隐私暂停 + Serde `camelCase`）已修**：后端拆出 `privacy_until`（300s）与 `set_clipboard_privacy_pause`，`ClipboardView` 已加 `#[serde(rename_all = "camelCase")]` 并补单测 `ipc_views_serialize_camel_case_fields`。
- ✅ **S-02（`PickedPath` & `NotesView` Serde `camelCase`）已修**：`PickedPath.is_dir` → `isDir`、`NotesView.markdown_dir` → `markdownDir` 与前端 `types.ts` 完全对齐。
- ✅ **B-03 + B-04（`NoteEditor.tsx` 待办即时回显与防抖保护）已修**：点击待办先 flush 500ms 防抖内未保存草稿、按 `editVersion` 防竞态覆盖，保存成功后复位 `fieldDirty`，不再触发冗余写回。
- ✅ **系统扫描强制重扫与噪声过滤、4 标签页设置、中文拼音全词库与统一检索、自由便签 MVP** 均已落地。

### 2.2 现存已知 Bug
- **无已知 P0/P1 代码 Bug**（全仓 48 项 Rust 单测 + 23 项 Vitest + TS 严格编译全绿），可直接进入 **Phase B** 功能开发。

---

## 3. 竞品对标与扬长避短选型

### 3.1 主流竞品参照与红线
- **借鉴（扬长）**：Raycast（`Ctrl+K` 统一二级动作、Quicklinks 带参模板、Snippets 变量片段）、uTools（拼音检索、剪贴板语义识别）、PowerToys Run（系统命令、内联计算器、窗口切换）、Flow Launcher（管理员运行、外挂 Everything）、Ditto（文件复制、多条合并）、**本机既有 `skills_note.pyw`**（本地 `SKILL.md` 自动扫描、1/2/3 列一屏紧凑卡片、双击顶栏折叠为 38px 迷你小条）。
- **明确不做（避短红线）**：❌ 第三方插件市场 / JS 插件沙箱；❌ 账号体系与自建云同步；❌ 自研全盘文件索引；❌ 重型富文本/双链知识库；❌ 全局鼠标中键/划词钩子。

---

## 4. 剩余待办优先级 × 难度执行排序总表（16:23 刷新，共 15 项）

> **排序规则**：仅保留**未完成功能项**（Phase A / A' 修复已全部清零），以**优先级（P1 > P2 > P3）为主序、实现难度（低 ★☆☆ < 中 ★★☆ < 高 ★★★）为次序**。

| 顺位 | 优先级 | 难度 | 所属阶段 | 任务项 | 涉及模块 / 说明 |
| :---: | :---: | :---: | :---: | :--- | :--- |
| 1 | **P1** | ★☆☆ 低 | Phase B（搜索与快捷补齐） | **B.1 内联零延迟计算器 & 程序员换算（四则/百分比/`0x`/`0b`/10 & 13 位时间戳）** | 新增 `src/lib/calculator.ts`，接入 `App.tsx` 首行直出、回车复制 |
| 2 | **P1** | ★☆☆ 低 | Phase B（搜索与快捷补齐） | **B.2 Quicklinks 带参模板（`gh {query}`）+ 原始路径/URL 直达 + 自定义网页搜索兜底** | `config.rs` / `search.ts` / `EntryEditor.tsx` / `App.tsx` |
| 3 | **P1** | ★★☆ 中 | Phase B（便签扩展） | **B.3 Skills 速查便签（内嵌视图，融合 `skills_note.pyw`）**：自动扫描 `~/.agents/skills` & `~/.zcode/skills` 的 `SKILL.md`、8 大分类筛选、紧凑/详细切换、左键复制/`Ctrl+Enter` 直接粘贴调用词、右键复制 `/slash` 或打开原文件，并接入主搜索（`s ` 与全局命中） | 新增 `src-tauri/src/skills.rs` + `src/components/SkillsBoard.tsx`，零 Python 依赖 |
| 4 | **P2** | ★☆☆ 低 | Phase C（剪贴板与搜索打磨） | **C.1 剪贴板语义动作补齐 HEX/RGB 颜色色块预览与时间戳识别 + 按天数自动过期** | `commands.rs` / `clipboard.rs` / `ClipList.tsx` / `Settings.tsx` |
| 5 | **P2** | ★☆☆ 低 | Phase C（剪贴板与搜索打磨） | **C.2 搜索可解释性优化**：`Highlight.tsx` 支持多词/模糊高亮 + 关键词命中徽标 + 主搜索框可选轻量聚合剪贴板最近 3 条 | `Highlight.tsx` / `ResultList.tsx` / `App.tsx` |
| 6 | **P2** | ★★☆ 中 | Phase C（剪贴板与搜索打磨） | **C.3 资源管理器文件复制支持（`CF_HDROP` 路径记录）** | `win_clip.rs` / `clipboard.rs` / `ClipList.tsx` |
| 7 | **P2** | ★★☆ 中 | Phase C（剪贴板与搜索打磨） | **C.4 独立直达快捷键（剪贴板 / 便签 / Skills 速查可选独立热键）** | 扩展 `shell.rs::HotkeyState` 支持多热键注册 |
| 8 | **P2** | ★★☆ 中 | Phase D（视觉、AI 与桌面浮窗） | **D.1 主题与材质系统**：明暗 + 材质（**Win11 26H2 原生 DWM 亚克力/云母** + GPU 毛玻璃 + 透明 + 纯色）+ 节日皮肤（圣诞节/万圣节/春节与丝滑氛围微动效）+ 托盘换色 | `main.rs` / `win.rs` / `config.rs` / `theme.ts` / `styles.css` / `Settings.tsx` |
| 9 | **P2** | ★★★ 高 | Phase D（视觉、AI 与桌面浮窗） | **D.2 AI CLI 快捷直达（`agy xxxx`）**：预置 `agy` 别名、`@项目目录` 解析、`{clip}` 注入、与 Skills 速查联动（`agy 用 <skill> 帮我处理：...`）、浮窗 Markdown + 代码高亮流式抽屉与外部终端双模式 | 新增 `src-tauri/src/ai_runner.rs` + `src/components/AiDrawer.tsx`，参数数组安全执行 |
| 10 | **P2** | ★★★ 高 | Phase D（视觉、AI 与桌面浮窗） | **D.3 统一桌面可折叠悬浮便签窗（升级复刻 `skills_note.pyw`）**：同时承载「Skills 1/2/3 列一屏速查板」与「自由便签钉桌面」，支持 Win11 圆角、拖动缩放、**双击顶栏折叠为 38px 迷你小条**、置顶、多档透明/毛玻璃与几何持久化 | Tauri 2 多窗底座，彻底替代独立 PySide6 进程 |
| 11 | **P2** | ★★☆ 中 | Phase D（验收与交付） | **D.4 实机验收与发布交付**：150% DPI（2560×1600 + 侧边停靠区）与多屏定位、中文 IME 实测、全主题走查、NSIS 安装包（`npx tauri build --bundles nsis`）与 `README.md` | 集中真机验证与打包 |
| 12 | **P3** | ★★☆ 中 | Phase E（按需选配与远期 AI） | **E.1 当前打开窗口快速切换（Win32 `EnumWindows`）** | 独立小模块，按需选配 |
| 13 | **P3** | ★★☆ 中 | Phase E（按需选配与远期 AI） | **E.2 外挂式 Everything 桥接（本机有装时 `f <词>` 查全盘文件）** | 零自研索引成本，按需选配 |
| 14 | **P3** | ★★☆ 中 | Phase E（按需选配与远期 AI） | **E.3 剪贴板多条合并粘贴 / 顺序粘贴** | 扩展 `ClipList` 多选与拼接 |
| 15 | **P3** | ★★★ 高 | Phase E（按需选配与远期 AI） | **E.4 远期内置 AI 快答（`? <问题>` 自备 API/Ollama，凭据隔离）+ 自然语言受限动作路由 + 可选本地适配层** | 承接 `PLAN.md` §2.5，默认关闭零常驻开销 |

---

## 5. 分阶段推进路线图（基于 16:23 现状）

```mermaid
flowchart LR
  Done["已完成基线 (16:23)\n快速启动 · 剪贴板 · 拼音搜索 · 自由便签\nRust 48/48 + Vitest 23/23 · 0 已知 Bug"] --> PB["Phase B: 计算器 · Quicklinks · Skills 速查"]
  Done --> PC["Phase C: 剪贴板/搜索细节补齐"]
  PB --> PD["Phase D: 主题材质 · agy 直达 · 桌面浮窗 · 交付"]
  PC --> PD
  PD --> PE["Phase E: 窗口切换 · Everything · 远期内置 AI"]
```

### Phase B：高爽感搜索工具 + Skills 速查便签
- **B.1 内联计算器与换算**：纯前端 `src/lib/calculator.ts`，识别算式（`128*24`）、进制（`0xff` / `0b1010`）、10/13 位时间戳，置顶单行显示结果、回车复制；
- **B.2 Quicklinks 与智能兜底**：URL/命令入口支持 `{query}` 占位符（`gh tauri` → GitHub 搜索）；主框输入原始路径/URL 直接提供“打开”；无匹配时提供可配置搜索引擎兜底；
- **B.3 Skills 速查便签**：新增 `src-tauri/src/skills.rs` 扫描 `~/.agents/skills/*/SKILL.md` 与 `~/.zcode/skills/*/SKILL.md`（支持自定义补充目录 + 外置 JSON 中文简述/分类覆盖表），前端在便签大类下提供 `自由便签 | Skills 速查` 切换，并接入主搜索（`s ` 前缀与全局搜索命中），左键复制/`Ctrl+Enter` 直接粘贴调用词、`Ctrl+K` 支持打开 `SKILL.md`。

### Phase C：剪贴板与搜索体验补齐
- **C.1** 剪贴板语义识别补齐 HEX/RGB 色块预览与时间戳转换；配置支持按天数自动过期（永不/7天/30天）；
- **C.2** `Highlight.tsx` 支持多词/模糊高亮，关键词命中行展示命中徽标，主框可选轻量聚合最近 3 条剪贴板；
- **C.3** 剪贴板支持 `CF_HDROP` 读取资源管理器复制的文件/文件夹路径列表；
- **C.4** 扩展 `HotkeyState` 支持剪贴板/便签/Skills 独立直达热键（默认留空，设置页按需录制）。

### Phase D：主题材质、AI 直达（`agy xxxx`）、桌面可折叠浮窗与发布交付
- **D.1 主题与材质系统**：基于 `[data-theme][data-skin][data-material]` 三正交维度，直接面向本机 Win11 26H2（Build 26300）启用 `DwmSetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE)` 原生 **Acrylic / Mica / Tabbed** + GPU 加速毛玻璃（`backdrop-filter`）+ 连续透明（50%–95%）+ 圣诞节/万圣节/春节三套节日皮肤与丝滑氛围微动效（含动效开关与可选节日日期提醒）、托盘图标同步换色；
- **D.2 AI CLI 快捷直达（`agy xxxx`）**：新增 `src-tauri/src/ai_runner.rs` 与 `src/components/AiDrawer.tsx`，预置 `agy`（可扩展 `claude`/`codex`/`gemini`），支持 `@项目目录` 自动解析已登记文件夹为 `cwd`、`{clip}` 剪贴板注入、与 Skills 速查一键联动（`agy 用 <skill> 帮我处理：...`）；`Enter` 在浮窗抽屉 Markdown + 代码高亮流式回显（支持取消/复制/粘贴/存便签），`Ctrl+Enter` 拉起外部终端交互会话；全链路参数数组传参杜绝 shell 注入；
- **D.3 统一桌面可折叠悬浮便签窗**：基于 Tauri 2 多窗复用并升级 `skills_note.pyw` 桌面交互——既可弹出「Skills 1/2/3 列一屏速查板」，也可将任意「自由便签钉在桌面」；具备 Win11 圆角、无边框拖动、右下角缩放自适应列数、**双击顶栏 / 点 `—` 一键折叠成 38px 迷你小条**、置顶（📌）、多档透明度/毛玻璃与位置尺寸记忆，彻底替代独立 PySide6 进程；
- **D.4 实机验收与交付**：150% DPI（2560×1600 + 侧边停靠区）与外接多屏居中验收、中文 IME 实测、全主题异常态走查、NSIS 安装包验证与 `README.md`。

### Phase E：按需选配与远期内置 AI
- **E.1** 当前窗口快速切换（Win32 `EnumWindows`）；
- **E.2** 外挂式 Everything 桥接（本机有装时 `f <词>` 查全盘文件，未装静默隐藏）；
- **E.3** 剪贴板多条合并粘贴 / 顺序粘贴；
- **E.4** 远期内置 AI 快答（`? <问题>` 自备 API Key / 本地 Ollama，凭据与 `launcher.json` 隔离）+ 自然语言受限动作路由（白名单 IPC 经用户确认后执行）。

---

## 6. 待用户确认的剩余决策点

*(注：原便签 JSON + Markdown 文件夹导出、拼音全词库、150% DPI / Win11 26H2 基线均已明确或落地，目前仅剩 5 项产品偏好待拍板)*

1. **主题与材质默认策略**（**推荐：默认“跟随系统浅深色 + Win11 原生亚克力/云母”，节日皮肤默认手动切换并提供“节日日期自动提醒/切换”开关**）
2. **`agy xxxx` 默认执行方式**（**推荐：`Enter` 走浮窗 Markdown 流式抽屉、`Ctrl+Enter` 拉起外部终端，设置页可反转**）
3. **主搜索框是否聚合剪贴板明细**（**推荐：当前已聚合“入口 + 便签 + 系统命令”，后续只需增加 `s ` / Skills 与可选最近 3 条剪贴板聚合**）
4. **独立快捷键数量**（**推荐：主热键 `Ctrl+Alt+Space` + 可选剪贴板/便签/Skills 直达热键，后三者默认关闭按需录制**）
5. **Phase E 选配项取舍**（窗口切换 / Everything 外挂 / 剪贴板多条合并 / 远期内置 AI `? ` 中哪些保留、哪些直接砍掉）

---

## 7. Phase A 修复记录（2026-12-11 15:55）

复检文档发现 B‑01/B‑02/B‑03 三项已全部修复，验证：`cargo test` **47 passed**（新增 `privacy_pause_outlives_the_paste_mute`）、`vitest` 23 passed、`npm run build` 通过、`cargo build` 通过；无头截图 `light-note-editor-todo.png`（编辑页勾选后复选框与正文同时更新）、`light/dark-privacy-pause.png`（5 分钟倒计时 + 立即恢复）。

| 编号 | 修复内容 | 位置 |
| :--- | :--- | :--- |
| **B-01** | `EmptyClipboard()` 改为在 `with_open` 闭包开头只调用一次；多格式写入改为 `put_block()` 不再清空；`alloc_block()` 在 `GlobalLock` 失败时 `GlobalFree` 后返回 `None` | `src-tauri/src/win_clip.rs:125-191` |
| **B-02** | 拆开两种静音：`paused`（粘贴回填 3 秒，`hide_window` 会 `resume`）与 `privacy_until`（用户主动暂停 `PRIVACY_PAUSE=300s`，关窗不取消、到时自动结束）；新增 `pause_privacy/cancel_privacy/privacy_remaining`、IPC `set_clipboard_privacy_pause`、`ClipboardView.privacy_remaining`；前端设置页与主界面显示剩余倒计时并支持「立即恢复」（仅轮询期间计时，倒计时结束即停止，不做常驻定时） | `clipboard.rs`、`commands.rs`、`main.rs`、`Settings.tsx`、`App.tsx`、`api.ts`、`types.ts` |
| **B-03** | `toggleNoteTodo` 返回保存后的 `NoteItem`；`NoteEditor` 立即 `setContent`，并用 `todoEcho` + `fieldDirty` 跳过这次回显触发的多余自动保存（用户仍有其他改动时照常保存） | `App.tsx`、`NoteEditor.tsx` |

仍未验证：真机粘贴图片到仅认 `CF_DIB` 的程序、隐私暂停跨窗口隐藏的实机行为（单测覆盖了状态机，真实 5 分钟倒计时由用户空闲时验收）。

### Phase A' 修复记录（2026-12-11 16:23）

| 编号 | 修复内容 | 位置 |
| :--- | :--- | :--- |
| **S-01 / S-02** | 为 `PickedPath`、`ClipboardView`、`NotesView` 补齐 `#[serde(rename_all = "camelCase")]` 并同步 `types.ts::NotesView.markdownDir`；新增 Rust 单测 `commands::tests::ipc_views_serialize_camel_case_fields` 防回归 | `src-tauri/src/commands.rs`、`src/lib/types.ts` |
| **B-04** | `NoteEditor` 为 4 个字段（标题/正文/标签/颜色）统一维护 `editVersion` + `fieldDirty`，自动保存成功后按版本复位 `fieldDirty`；点击待办勾选前若有未落盘编辑先取消防抖定时器并 `await onSave(buildDraft())`，再调用 `onToggleTodo` 且校验版本防覆盖新输入 | `src/components/NoteEditor.tsx` |

验证结果：`cargo test` **48 passed, 0 failed**、`npm run build` 通过、`vitest` **23 passed, 0 failed**。

### 顺手修正文档中的两处误判
- `set_clipboard_history` 前端**有**被调用：设置页「记录新复制的内容」`change({ history })` → `saveConfig`，后端 `save_config` 按 `history` 变化调用 `record_now`，与 `set_clipboard_history` 等价；后者保留给托盘/外部调用，不清理。
- B‑03 的实际表现：变更后 `content` state 并**没有**被勾选动作修改（父组件 `note` prop 也不会刷新），所以编辑页复选框视觉不变，直到手动编辑触发保存；修复即上文。

---

## 8. Phase B/C 落地记录（2026-12-11 17:40）

| 任务 | 状态 | 落地位置与验证 |
| :--- | :--- | :--- |
| B.1 内联计算器 | 完成 | `src/lib/calculator.ts`；`128*24+0xff` → 3,327 置顶，回车复制；7 项单测 |
| B.2 Quicklinks | 完成 | `src/lib/quicklinks.ts`；目标含 `{query}` 的入口按「名称 空格 内容」展开；2 项单测 |
| B.2 网页搜索兜底 | 完成 | 设置「搜索」页，默认关闭；`search-fallback.json`；`cargo test fallback_builds_engine_urls` |
| B.3 Skills 速查 | 完成 | `src-tauri/src/skills.rs` + `SkillsBoard.tsx`；本机实测 47 个技能；6 项单测 |
| C.1 按天过期 | 完成 | `retention_days` + `prune_with_age`；`retention_days_drops_old_unpinned_items_only` |
| C.1 颜色/时间戳 | 完成 | `color_only` / `timestamp_only` → `Ctrl+K` 动作；`colours_and_timestamps_get_copy_actions` |
| C.2 多词高亮/徽标 | 完成 | `highlightParts` + 关键词徽标；2 项单测 |
| C.2 聚合剪贴板 | 完成 | `mergeRows({ clips })`，≥2 字符时附 50 条文本里的匹配项 |
| C.3 CF_HDROP | 完成 | `read_files` / `write_files` / `reveal_clip_files`；3 项单测（去重、路径形状、保留期） |
| C.4 独立热键 | 完成（2026-12-12） | `DirectHotkeys`（history/notes/skills 三槽位，默认关）+ `HotkeyState::sync_directs`；直达键与托盘共用 `open_view`；设置页新增区块；单元/前端测试全绿，真机未验收 |
| D 组（主题材质、`agy` 直达、桌面浮窗、交付） | 未做 | — |

合计：`cargo test` 58 项、`vitest` 36 项、`npm run build` 通过。实机验收清单：Explorer 复制文件 → 剪贴板出现文件行 → 回车粘贴到另一个文件夹；颜色行 `Ctrl+K`；`s ` 技能；`128*24` 计算器；`gh tauri` 快捷链接。
