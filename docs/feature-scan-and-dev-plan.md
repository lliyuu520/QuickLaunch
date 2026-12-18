# QuickLaunch 功能扫描报告与开发计划

> **文档性质**：代码复检 + 竞品扬长避短选型 + 分阶段开发计划。  
> **最新进度**：2026-12-15～18 的功能增量与优化路线见第 12 节（阶段一～五完成）；2026-12-12 代码评审口径见第 11 节；第 8–10 节保留历史验证记录。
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

## 1. 四大核心功能现状总览（2026-12-12 13:22 核验快照）

| 功能模块 | 当前状态 | 估算完成度 | 编译与测试实测状态 | 已落地核心能力（代码事实） | 现存 Bug 与剩余缺口 |
| :--- | :--- | :---: | :--- | :--- | :--- |
| **① 快速启动** | **核心完成**（K-01 死锁已修，待真机复验） | ~98% | Rust 61/61 通过；前端 build 通过 | 4 类入口、Store 应用 COM 启动、图标缓存、强制重扫、12 个内置系统命令、`Ctrl+K` 二级动作、Quicklinks `{query}`、便携模式诊断、三槽位独立直达热键配置与设置页 | 1. ✅ **[P0 死锁 K-01 已修]** `apply()` 改为释放 `current` 锁后再调 `sync_directs()`，`main.rs` 降级分支补调；<br>2. **[P2 部分已修]** `restart_app` 保留原实例保护直到退出，替代进程等待交接；`setup_isolated` 在 Release `panic=abort` 下 `catch_unwind` 无效仍保留；<br>3. 待实机验收与 NSIS 打包、`README.md` |
| **② 剪贴板历史** | **功能闭环完成**（K-02 已修，待真机复验） | ~96% | Rust 单测全绿（新增 DROPFILES 布局测试）；`vitest` `clips.ts` 9/9 通过 | 文本/PNG+CF_DIB 图片/文件列表（`CF_HDROP` 框架）、按天过期（`retention_days`）、5 分钟隐私暂停与倒计时、URL/目录/JSON/颜色/时间戳语义动作、全文/大图预览；剪贴板历史在独立页 | 1. ✅ **[P0 K-02 已修]** `DROPFILES.fWide` 由 `units[4]` 改到 `units[8]`，并补字节布局单测；<br>2. 选配未做：多条合并粘贴 |
| **③ 搜索** | **核心与进阶均完成** | ~95% | `vitest` `search.ts` 9/9、`calculator` 7/7、`quicklinks` 2/2、`Highlight` 2/2、`commands` 3/3 通过 | 全词库中文拼音 + 多词 AND + 路径/域名 + 模糊子序列、多词高亮（`highlightParts`）与关键词徽标、**内联计算器/进制/时间戳**、**Quicklinks `{query}`**、**网页搜索兜底**、聚合启动入口与系统命令；`n ` / `c ` / `s ` 直达专用入口 | 选配未做：外挂 Everything 桥接（`f `）、当前窗口快速切换 |
| **④ 快捷便签 & Skills** | **自由便签 + 内嵌 Skills 速查落地**（K-03 已修） | ~88% | Rust `notes` 6/6、`skills` 6/6；`vitest` `notes` 4/4 | 独立 `notes.rs` + `notes.json` 原子存储与损坏保护、`n ` 1 秒捕获、剪贴板转便签、`- [ ]` 待办与即时回显、`{date}`/`{time}`/`{clipboard}` 片段展开、可选 Markdown 文件夹导出；**Skills 速查板**（`skills.rs` + `SkillsBoard.tsx`，自动扫 `~/.agents/skills` & `~/.zcode/skills`） | 1. ✅ **[P1 K-03 已修]** `s <词>` 回车按 `SKILL.md` 路径定位，过滤与排序不再错选；<br>2. 未做：**统一桌面可折叠悬浮便签窗**（替代独立 PySide6 `skills_note.pyw`） |
| **⑤ 主题材质 / ⑥ AI 直达** | **规划中（未开始）** | 0% | — | 现有基础 `light`/`dark` 跟随系统 + 全 CSS 变量体系（`main.rs:289` 仍 `.transparent(false)`） | 主题与 Win11 原生材质（亚克力/云母/毛玻璃/透明 + 圣诞/万圣/春节皮肤）、`agy xxxx` AI CLI 快捷直达、远期内置 AI 均待开发 |

### 2026-12-12 13:22 实测验证基线（全部通过）

| 检查命令 | 12-11 09:25 | 12-11 16:23 | **12-12 13:22** | 实测明细 |
| :--- | :---: | :---: | :---: | :--- |
| `cargo test --manifest-path src-tauri/Cargo.toml` | 编译失败 | 48 passed | **✅ 60 passed, 0 failed** | 新增 `skills`(6)、`clipboard` 文件/保留期/哈希(3)、`commands` 颜色/时间戳/兜底(2)、`discover` 过期缓存(1) |
| `npm run build`（`tsc --noEmit && vite build`） | 通过 | 通过 | **✅ 通过** | 60 modules，TypeScript 严格模式 0 error，产物 `440.41 kB` |
| `npm test`（`vitest run`） | 12 passed | 23 passed | **✅ 40 passed, 0 failed** | 8 个测试文件全部通过（新增 `calculator`/`quicklinks`/`Highlight`/`errors` 等） |
| 契约与静态审计（Serde / 47 IPC / 11 事件 / NUL） | 多处缺口 | 契约对齐 | **✅ 全部对齐** | 所有跨 IPC 结构体均已 `camelCase`；11 个 `launcher://` 事件双端 1:1 匹配；0 NUL 字节 |

---

## 2. 复检关键代码发现（逐模块核对）

### 2.1 已关闭问题与落地确认（截至 2026-12-12 13:22）
- ✅ **Phase A & A' 全部修复完成**：Store 应用 COM 启动、托盘菜单与开机启动同步、`win_clip.rs` 双格式图片写入、剪贴板 5 分钟隐私暂停与 `ClipboardView`/`PickedPath`/`NotesView` `camelCase` 契约、`NoteEditor` 待办防抖同步均已验证闭环。
- ✅ **Phase B & C 全部功能代码落地**：内联计算器（`calculator.ts`）、Quicklinks `{query}`（`quicklinks.ts`）与网页搜索兜底、Skills 速查板（`skills.rs` + `SkillsBoard.tsx`）、按天过期、颜色/时间戳动作、多词高亮与关键词徽标、`CF_HDROP` 文件复制、三槽位独立直达热键（`DirectHotkeys`）。

### 2.2 本次深度核验（12-12 13:22）新发现的 Bug 与隐患（单元测试未覆盖）

| 优先级 | 编号 | 文件与精确位置 | 问题根因（代码事实） | 修复方向 |
| :---: | :--- | :--- | :--- | :--- |
| **P0** | **K-01** | `src-tauri/src/shell.rs:125-140, 224-265` & `main.rs:219-230` | **同线程 Mutex 死锁**：`HotkeyState::apply()` 持有 `self.current.lock()` 时直接调用 `self.sync_directs()`；只要配置了任意非空直达热键，`sync_directs()` → `reserved()` → `self.current()` 再次尝试锁 `self.current` 导致**永久死锁**。叠加 `main.rs` 后台线程执行 `run_setup`，配置直达热键后重启会卡成无窗无托盘僵尸进程；另 `main.rs:226` 主热键降级分支漏调 `sync_directs()` | 在 `apply()` 中先 `drop(current)` 释放锁再调用 `sync_directs()`；`main.rs` 主热键注册失败走 `register_fallback()` 后同样调用 `sync_directs()` |
| **P0** | **K-02** | `src-tauri/src/win_clip.rs:124-135` | **`DROPFILES.fWide` 偏移写错**：`write_files()` 写入 `units[4] = 1` 注释为 `fWide`，但 Win32 `DROPFILES` 布局为 `pFiles(0..4)` + `pt(4..12)` + `fNC(12..16)` + `fWide(16..20)`，**`fWide` 位于 `units[8]`**；`units[4]` 实为 `pt.y`，导致 `fWide == 0`（ANSI），Explorer 会把 UTF-16 路径在 `\0` 截断成 `"C"`，真机粘贴文件必失败 | 将 `units[4] = 1` 修正为 `units[8] = 1`，并补 `DROPFILES` 字节布局单元测试（同时可校验 `read_files` 的 `fWide` 标志） |
| **P1** | **K-03** | `src/App.tsx:1236-1241, 874-882` | **Skill 回车定位被重置**：主搜索激活 `skill` 行先 `setSkillActive(idx)` 再调用 `openSkillsView()`，而 `openSkillsView()` 内部第 878 行无条件执行 `setSkillActive(0)`，直接覆盖刚定位的索引（且 `activateRow` 依赖数组漏了 `visibleSkills`、`openSkillsView`） | `openSkillsView(initialIndex = 0)` 支持传入初始选中索引并补齐依赖数组 |
| **P2** | **K-04** | `commands.rs:1074-1086`、`main.rs:168-185`、`Cargo.toml:40`、`package.json:17` | ① 便携模式 `restart_app` 先 `spawn` 再 `app.exit(0)` 存在单实例互斥体竞态；<br>② `setup_isolated` 的 `catch_unwind` 在 Release `panic = "abort"` 下不生效，且后台线程与 `tauri::run()` 存在 `app.manage` 竞态窗口；<br>③ `package.json` 中 `playwright-core` 误置 `dependencies`（应移入 `devDependencies`）；`commands.rs::refresh_skills` 未被前端调用 | 按优先级顺手清理：重启前释放互斥体或子进程短暂重试；收口依赖与未用 command |

---

## 3. 竞品对标与扬长避短选型

### 3.1 主流竞品参照与红线
- **借鉴（扬长）**：Raycast（`Ctrl+K` 统一二级动作、Quicklinks 带参模板、Snippets 变量片段）、uTools（拼音检索、剪贴板语义识别）、PowerToys Run（系统命令、内联计算器、窗口切换）、Flow Launcher（管理员运行、外挂 Everything）、Ditto（文件复制、多条合并）、**本机既有 `skills_note.pyw`**（本地 `SKILL.md` 自动扫描、1/2/3 列一屏紧凑卡片、双击顶栏折叠为 38px 迷你小条）。
- **明确不做（避短红线）**：❌ 第三方插件市场 / JS 插件沙箱；❌ 账号体系与自建云同步；❌ 自研全盘文件索引；❌ 重型富文本/双链知识库；❌ 全局鼠标中键/划词钩子。

---

## 4. 剩余待办优先级 × 难度执行排序总表（12-12 13:35 刷新，共 9 项）

> **排序规则**：仅保留**未完成功能项**（Phase A / A' / B / C 已落地项移入第 7–8 节记录，Phase C' 的 K-01~K-04 已移入第 10 节），以**优先级（P0 > P1 > P2 > P3）为主序、实现难度（低 ★☆☆ < 中 ★★☆ < 高 ★★★）为次序**。

| 顺位 | 优先级 | 难度 | 所属阶段 | 任务项 | 涉及模块 / 说明 |
| :---: | :---: | :---: | :---: | :--- | :--- |
| 1 | **P2** | ★★☆ 中 | Phase D（视觉、AI 与桌面浮窗） | **D.1 主题与材质系统**：明暗 + 材质（**Win11 26H2 原生 DWM 亚克力/云母** + GPU 毛玻璃 + 透明 + 纯色）+ 节日皮肤（圣诞节/万圣节/春节与丝滑氛围微动效）+ 托盘换色 | `main.rs` / `win.rs` / `config.rs` / `theme.ts` / `styles.css` / `Settings.tsx` |
| 2 | **P2** | ★★★ 高 | Phase D（视觉、AI 与桌面浮窗） | **D.2 AI CLI 快捷直达（`agy xxxx`）**：预置 `agy` 别名、`@项目目录` 解析、`{clip}` 注入、与 Skills 速查联动（`agy 用 <skill> 帮我处理：...`）、浮窗 Markdown + 代码高亮流式抽屉与外部终端双模式 | 新增 `src-tauri/src/ai_runner.rs` + `src/components/AiDrawer.tsx`，参数数组安全执行 |
| 3 | **P2** | ★★★ 高 | Phase D（视觉、AI 与桌面浮窗） | **D.3 统一桌面可折叠悬浮便签窗（升级复刻 `skills_note.pyw`）**：同时承载「Skills 1/2/3 列一屏速查板」与「自由便签钉桌面」，支持 Win11 圆角、拖动缩放、**双击顶栏折叠为 38px 迷你小条**、置顶、多档透明/毛玻璃与几何持久化 | Tauri 2 多窗底座，彻底替代独立 PySide6 进程 |
| 4 | **P2** | ★★☆ 中 | Phase D（验收与交付） | **D.4 实机验收与发布交付**：150% DPI（2560×1600 + 侧边停靠区）与多屏定位、中文 IME 实测、Explorer 文件粘贴/直达热键/颜色/Skills/计算器/Quicklinks/**Phase C' 四项修复**真机验收、全主题走查、NSIS 安装包（`npx tauri build --bundles nsis`）与 `README.md` | 集中真机验证与打包 |
| 5 | **P2** | ★★☆ 中 | Phase D（技术债） | **`setup_isolated` 的 `catch_unwind` 在 Release `panic="abort"` 下失效**：改为前置 COM/配置失败处理，或调整 panic 策略 | `main.rs` / `Cargo.toml`，与 D 组一起评估 |
| 6 | **P3** | ★★☆ 中 | Phase E（按需选配与远期 AI） | **E.1 当前打开窗口快速切换（Win32 `EnumWindows`）** | 独立小模块，按需选配 |
| 7 | **P3** | ★★☆ 中 | Phase E（按需选配与远期 AI） | **E.2 外挂式 Everything 桥接（本机有装时 `f <词>` 查全盘文件）** | ✅ **已实现（2026-12-15，issue #1）**：`src-tauri/src/everything.rs` + `everything_search`/`open_file` 命令；`f ` 前缀，防抖 120ms + 序号防竞态；无 `es.exe` 时静默隐藏 |
| 8 | **P3** | ★★☆ 中 | Phase E（按需选配与远期 AI） | **E.3 剪贴板多条合并粘贴 / 顺序粘贴** | 扩展 `ClipList` 多选与拼接 |
| 9 | **P3** | ★★★ 高 | Phase E（按需选配与远期 AI） | **E.4 远期内置 AI 快答（`? <问题>` 自备 API/Ollama，凭据隔离）+ 自然语言受限动作路由 + 可选本地适配层** | 承接 `PLAN.md` §2.5，默认关闭零常驻开销 |

---

## 5. 分阶段推进路线图（基于 12-12 13:35 现状）

```mermaid
flowchart LR
  Done["已完成基线 (12-12 13:22)\nPhase A/A'/B/C 全部代码落地\nRust 60/60 + Vitest 40/40"] --> PC2["Phase C' 已完成 (12-12 13:35)\nK-01 死锁 / K-02 fWide / K-03 Skill定位 / K-04 清理\nRust 61/61 + Vitest 40/40"]
  PC2 --> PD["Phase D: 主题材质 · agy 直达 · 桌面浮窗 · 实机交付"]
  PD --> PE["Phase E: 窗口切换 · Everything · 多条合并 · 远期内置 AI"]
```

### Phase C'：核验 Bug 止血（✅ 2026-12-12 13:35 完成，记录见第 10 节）
- ✅ **K-01** 修复 `shell.rs::HotkeyState::apply()` 释放 `current` 锁后再调 `sync_directs()`，并在 `main.rs` 降级分支补调 `sync_directs()`；
- ✅ **K-02** 修复 `win_clip.rs::write_files()` `DROPFILES.fWide` 偏移（`units[4]` → `units[8]`）并补字节布局单测；
- ✅ **K-03** 修复 `App.tsx::openSkillsView(initialIndex = 0)` 保留主搜索跳转过来的目标 Skill 索引；
- ✅ **K-04** 收口 `restart_app` 单实例竞态、`playwright-core` 依赖分组与未用 `refresh_skills`；`setup_isolated` 的 `catch_unwind` 问题保留（见第 4 节 P2 技术债）。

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

*(注：便签 JSON+Markdown 导出、拼音全词库、独立直达热键等均已落地，仅剩 3 项产品偏好待拍板)*

1. **主题与材质默认策略**（**推荐：默认“跟随系统浅深色 + Win11 原生亚克力/云母”，节日皮肤默认手动切换并提供“节日日期自动提醒/切换”开关**）
2. **`agy xxxx` 默认执行方式**（**推荐：`Enter` 走浮窗 Markdown 流式抽屉、`Ctrl+Enter` 拉起外部终端，设置页可反转**）
3. **Phase E 选配项取舍**（窗口切换 / Everything 外挂 / 剪贴板多条合并 / 远期内置 AI `? ` 中哪些保留、哪些直接砍掉）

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
| C.2 聚合剪贴板 | 历史实现，已停用 | 普通启动搜索现不聚合；保留 `c ` 进入剪贴板搜索 |
| C.3 CF_HDROP | 完成 | `read_files` / `write_files` / `reveal_clip_files`；3 项单测（去重、路径形状、保留期） |
| C.4 独立热键 | 完成（2026-12-12） | `DirectHotkeys`（history/notes/skills 三槽位，默认关）+ `HotkeyState::sync_directs`；直达键与托盘共用 `open_view`；设置页新增区块；单元/前端测试全绿，真机未验收 |
| D 组（主题材质、`agy` 直达、桌面浮窗、交付） | 未做 | — |

合计：`cargo test` 58 项、`vitest` 36 项、`npm run build` 通过。实机验收清单：Explorer 复制文件 → 剪贴板出现文件行 → 回车粘贴到另一个文件夹；颜色行 `Ctrl+K`；`s ` 技能；`128*24` 计算器；`gh tauri` 快捷链接。

---

## 9. 深度核验记录（2026-12-12 13:22）

- **实测基线**：`cargo test` **60 passed, 0 failed** · `vitest` **40 passed, 0 failed**（8 文件）· `npm run build` 通过（60 模块）；Serde `camelCase`、47 个 IPC 与 11 个 `launcher://` 事件双端审计全部对齐，全仓 0 个 NUL 字节。
- **新发现真机阻断问题（已纳入 Phase C'，真机验收前必修）**：
  - **K-01（P0 · 死锁）**：`shell.rs:125-140, 224-265` `apply()` 持有 `self.current.lock()` 时调 `sync_directs()` → `reserved()` → `self.current()` 重入同一非重入 `Mutex` 造成永久死锁（配置任一直达热键后重启/改主热键即触发；且 `main.rs:226` 降级分支漏调 `sync_directs()`）。
  - **K-02（P0 · 文件粘贴失效）**：`win_clip.rs:124-135` `write_files()` 把 `DROPFILES.fWide` 误写到 `units[4]`（`pt.y`），实际应为 `units[8]`（字节偏移 16），导致 Explorer 按 ANSI 解析 UTF-16 路径而截断失败。
  - **K-03（P1 · 交互定位重置）**：`App.tsx:1236-1241, 874-882` 主搜索激活 Skill 行先 `setSkillActive(idx)` 后 `openSkillsView()`，被后者内部的 `setSkillActive(0)` 覆盖。
  - **K-04（P2 · 工程清理）**：`commands.rs:1074-1086` `restart_app` 单实例互斥体竞态；`main.rs:168-185` `catch_unwind` 与 Release `panic = "abort"` 冲突；`package.json:17` `playwright-core` 应移入 `devDependencies`；`commands.rs::refresh_skills` 未被前端调用。

---

## 10. Phase C' 修复记录（2026-12-12 13:35）

4 项核验 Bug 逐条只读复核全部成立后修复：`cargo test` **61 passed, 0 failed**（新增 1 项 DROPFILES 布局单测）· `vitest` **40 passed, 0 failed** · `npm run build` 通过（60 模块，`440.42 kB`）· `cargo check --release` 通过（覆盖 `panic = "abort"` 配置）。

| 编号 | 状态 | 修复内容 | 位置 |
| :--- | :--- | :--- | :--- |
| **K-01** | ✅ 已修 | 成功分支在 `*current = Some(next)` 之后 `drop(current)` 释放锁，再调 `sync_directs()`（`sync_directs → reserved → current()` 才不会再重入同一 `Mutex`）；`main.rs` 主热键注册失败走 `register_fallback()` 后补调 `sync_directs()`，直达热键不再随主键失败一起失效 | `src-tauri/src/shell.rs`、`src-tauri/src/main.rs` |
| **K-02** | ✅ 已修 | `write_files()` 的载荷构造抽成纯函数 `dropfiles_bytes()`，`fWide` 改写到 `units[8]`（字节偏移 16），`units[4]` 归还 `pt.y`；新增 `dropfiles_header_marks_the_path_list_wide` 断言 `fWide == 1`、`pt` 全 0、`fNC == 0`、路径可原样还原 | `src-tauri/src/win_clip.rs` |
| **K-03** | ✅ 已修 | `openSkillsView(initialIndex = 0)` 接受初始索引，`activateRow` 直接把目标 Skill 索引传进去（不再先 `setSkillActive` 再被覆盖）；`activateRow` 依赖数组补 `openSkillsView`、`visibleSkills`。`onOpenSkills(() => openSkillsView())` 保留箭头包装，避免 Tauri 事件对象被当成索引 | `src/App.tsx` |
| **K-04** | ✅ 部分已修 | ① `restart_app` 在 `spawn` 之前先 `release()` 单实例互斥体（新增 `InstanceGuard` 挂进 `app.manage`），消除新进程抢先失败退出的竞态；<br>② `playwright-core` 移入 `devDependencies`（全仓无引用，属截图验证遗留）；<br>③ 删除未被前端调用的 `commands::refresh_skills` 及其 handler 注册（前端走 `skills_view(force)`）；<br>④ **`setup_isolated` 的 `catch_unwind` 问题保留未改**：`Cargo.toml` 的 `panic = "abort"` 确实让 `catch_unwind` 在 Release 下失效，改造需调整 panic 策略或前置 COM 失败处理，风险面大于收益，留待 Phase D 评估 | `src-tauri/src/commands.rs`、`src-tauri/src/main.rs`、`package.json` |

**仍未验证（需真机）**：K-02 的实际 Explorer 粘贴（复制文件 → 另一个文件夹 `Ctrl+V`）；K-01 配置直达热键后重启/改主键不再卡死；K-04 便携模式「重启应用」；K-03 主搜索对 Skill 回车后选中项保持。这 4 项建议并入 D.4 实机验收清单。

## 11. 代码评审修复（2026-12-12）

- **现行交互**：普通启动搜索不聚合便签、剪贴板历史或 Skills；保留 `n ` / `c ` / `s `。`s <词>` 回车按文件路径定位，技能页按用途分为两列，卡片可复制、打开 `SKILL.md`，双击仍粘贴。保留图钉和便签鼠标入口，不启动 Phase D.1–D.3。
- **分类文件**：`skills-layout.json` 与 `launcher.json` 同目录，无需迁移；首次点「编辑分类」才创建，模板只填现有技能的分类 ID，不改源 `SKILL.md`，无效分类归入「其他」。浅深色配色分别由 CSS 变量控制。
- **原生与交互边界**：窗口按目标屏工作区限宽限高，切页留在当前屏并丢弃旧代次请求；便携重启启动失败时保留旧进程、单实例保护及热键；文件复制回写 CF_HDROP，并附路径文本；读取支持 ANSI / UTF-16LE。动作菜单先消费 Esc，便签「编辑」进入编辑器。
- **自动验证**：Rust 71 项、Vitest 42 项均通过；`npm run build`、`cargo check --release --manifest-path src-tauri/Cargo.toml` 与 `git diff --check` 通过。当前注册 48 个 IPC 命令。
- **待真机复验**：混合 DPI 外接屏、任务栏侧停靠、快速隐显、Explorer 与纯文本编辑器间文件复制粘贴、便携重启及热键交接、WebView2 上的 Esc 层级与深色呈现。

## 12. 2026-12-15 至 12-18 进展快照

> 状态时间：2026-12-18 11:20（未启动 GUI，未做真机验收）。第 1 节为 12-12 快照，新增/变更以本节为准。优化过程的逐阶段记录见 `docs/optimization-roadmap-2026-12-17.md`。

### 12.1 功能与交互变更

| 项 | 状态 | 落地位置与说明 |
| :--- | :--- | :--- |
| 文字转二维码 | ✅ 实现（12-15），待真机 | `docs/qr-code-design.md`：后端 Rust `qrcode` 0.15 生成矩阵（M 容量不足降 L、4 模块静区、PNG），`src-tauri/src/qr.rs` 8 项单测；5 个 IPC `build_qr` / `build_note_qr` / `copy_qr_image` / `copy_qr_text` / `save_qr_png`（原生另存对话框，路径不下发前端）；`QrView.tsx` 左右分栏（260px 白底单 `<path>` SVG + 原文/元信息/内联反馈）；入口：`qr <文本>` 前缀、`Ctrl+K` 动作菜单、剪贴板/便签行内图标按钮、Overlay 页脚；复制图片/文本走后端并 `mark_own_write`，不写入剪贴板历史 |
| 去顶栏页签、改输入调用 | ✅ 实现（12-15～16） | 剪贴板/便签/技能/二维码均不设顶栏页签；顶栏只留 设置/钉住/主题 三个图标，「管理入口」移入设置面板；`Esc` 先回启动视图、再按才隐藏；前缀 `c ` / `n ` / `s ` / `qr ` / `f ` |
| Everything 桥接（E.2） | ✅ 实现（12-15），12-18 补豁免与性能 | `docs/everything-bridge.md`：`f <词>` 调 `es.exe`（路径探测缓存、1s 超时、`async + spawn_blocking` 离开主线程、200ms 防抖 + 序号防竞态）；`DEFAULT_EXEMPT` + 设置项 `everythingExempt` 覆盖，先过滤再截 8 条；区分等待/无结果/未安装/失败；`open_file` 打开结果 |
| 启动页 2×5 置顶常用区 | ✅ 实现（12-17） | `QuickDock.tsx` + `src/lib/dock.ts`：只放置顶入口、按使用次数排序、最多 10 格；`Alt+1`～`Alt+9`、`Alt+0` 启动对应格；空位保留占位，悬停右上角 `×` 取消置顶；搜索视图高度 `SEARCH_HEIGHT = 515`；空查询时下方列表不再重复置顶项 |
| Skills 速查板重做 | ✅ 实现（12-14～15） | `skill_layout.rs` + `skill_catalog.json`（47 条内置分类表）+ 用户 `skills-layout.json` 三层合并，两列按用途分组；行操作只留「复制」「打开」，双击仍粘贴；`s <词>` 回车定位到目标技能 |
| 优化路线阶段一～三 | ✅ 完成（12-17～18） | 见 `docs/optimization-roadmap-2026-12-17.md`「执行记录」1–3：P0 正确性、P1 性能、P1 搜索与交互（含 `f ` 状态、快捷链接最长词组、dock 键盘操作） |
| 优化路线阶段四（存储） | ✅ 完成（12-18），待真机 | `paths.rs` 接入 `main.rs` / `commands.rs`（常规路径不变，便携设置不再写宿主 AppData，`DataInfo` 增 `dataDir`）；`storage.rs` 原子写入/损坏备份接入配置、便签、剪贴板与 sidecar 设置；`config/history.rs` 补齐 `ConfigBackups` 与 `Store::restore`（`expectedRevision` 版本核对、候选先校验、提交调用方检查过的候选，损坏文件恢复/重置分别留档）；注册 `list_config_backups` / `restore_config_backup` IPC 并与 `save_config` 同样同步热键/直达键/便签目录/剪贴板菜单；便签 Markdown 镜像保留冲突文件并通过 `NotesView.markdownWarning` 提示；设置「数据」页等待 `data_info` 后显示真实配置/数据位置 |
| 优化路线阶段五（维护重构） | ✅ 完成（12-18），待真机 | `commands.rs` 拆为门面 + `commands/` 8 个子模块（`pub use` 保持 62 个 IPC 路径与签名不变）；`App.tsx` 抽出 `TopBar`/`SearchBanners`/`SearchBody`/`StatusBar`/`ActionMenu`、`launcherSearch.ts`/`searchRows.ts`、`launcherKeys.ts`、`windowEvents.ts`/`feedback.ts`（2366 → 1712 行）；补 5 项前端内联单测 |
| 阶段六（可选扩展） | 未开始 | 主题材质/桌面浮窗/AI 直达仍按第 11 节口径先确定需求后再做 |

### 12.2 验证状态（2026-12-18 12:15）

- `cargo test`：**123 passed, 0 failed, 1 ignored**。
- `cargo check --release`：通过（仅 3 个既有 test 专用 helper 的 `dead_code` 警告）。
- `npm test`（`vitest run`）：**99 passed, 0 failed**（22 文件）。
- `npm run build`（`tsc --noEmit && vite build`）：通过（80 modules，JS 476.54 kB / CSS 25.91 kB）。
- `git diff --check`：通过。
- 真机验收未做：便携实例隔离、配置备份列表/恢复与热键交接、便签 Markdown 冲突提示、混合 DPI/多屏、中文 IME、热键冲突、二维码实扫与另存对话框、Everything 实机。
