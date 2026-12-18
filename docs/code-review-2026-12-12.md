# QuickLaunch 代码评审报告（2026-12-12）

> **评审基准**：当前工作区未提交变更相对 `HEAD`（`a008150 merge: 合入发布验收与直达热键`），包含 15 个已修改文件与 2 个未跟踪文件（`src-tauri/src/skill_layout.rs`、`src-tauri/src/skill_catalog.json`）。  
> **评审方式**：沿 **Standards**、**Spec**、**Correctness & Security** 三个独立维度并行评审，三轴独立呈现、不合并重排。  
> **自动化验证基线**（评审启动时实测）：`cargo test` 65/65 通过 · `npm test`（Vitest）40/40 通过 · `npx tsc --noEmit` 0 error。（注：评审期间 `src/App.tsx`、`src/components/SkillsBoard.tsx`、`src/styles.css` 出现少量并发编辑，以下结论已按当前磁盘最新代码核对，建议合入前重跑全量测试与构建。）

---

## 一、Standards（规范与代码质量）

### 1. 文档规范违规（Hard Violations）

1. **CRLF 换行违反 `.gitattributes:1-2`（`* text=auto eol=lf`，强制 LF）**
   - 6 个修改/新增文件全量为 CRLF：
     - `src-tauri/src/skills.rs`
     - `src/components/ManageEntries.tsx`
     - `src/components/NoteList.tsx`
     - `src/components/SkillsBoard.tsx`
     - `src/styles.css`
     - `src-tauri/src/skill_catalog.json`（未跟踪）
2. **硬编码浅色色值违反 `PLAN.md §2.1:40`（色值收口为 CSS 变量，深色由 `[data-theme="dark"]` 覆盖）**
   - `src-tauri/src/skill_catalog.json:6-50` 与 `src-tauri/src/skill_layout.rs:118-119` 硬编码仅适配浅色的十六进制色值（如 `#EEF2FF`、`#F1F5F9`），经 `src/components/SkillsBoard.tsx:181` 内联 `style` 覆盖 `--skill-accent` / `--skill-tint`，绕开 `[data-theme="dark"]`，深色模式下分类标题与徽标底色无适配。

> **已核对合规**：新增 IPC 结构体（`SkillsView`、`SkillCategory`、`SkillLayoutEntry`、`SkillLayout`、`SkillItem`）均已标注 `#[serde(rename_all = "camelCase")]`；无伪造 IPC；无 `GLOSSARY.md` / `docs/adr/` 按 `docs/agents/domain.md:11` 静默跳过。

### 2. 代码异味（Fowler Smells — Judgement Calls）

- **Duplicated Code**
  - `src/App.tsx:312-328`：`feedback` 与 `clipFeedback` 各自重复一套 `setTimeout` 自动清除 `useEffect`，可抽取共用 hook。
  - `src-tauri/src/commands.rs:993-996, 1021-1024`（及已有 `1087-1090`）：多处重复通过 `Path::new(&store.snapshot_path()).parent()` 取配置目录，应在 `Store` 增加 `dir()`。
  - `src-tauri/src/skill_layout.rs:114-121` 与 `src-tauri/src/skill_catalog.json:45-50` 重复定义 `"other"` 分类元数据。
- **Primitive Obsession**
  - `src-tauri/src/commands.rs:205`、`src-tauri/src/shell.rs:638-645`、`src/lib/api.ts:44`：`set_view_height(view: String)` 传裸字符串匹配 `"skills"`；同文件 `shell.rs:627` 已有 `ShowMode` 枚举可复用。
  - `src/components/SkillsBoard.tsx:10` `SkillGroupId` 退化为裸 `string`；`src-tauri/src/skill_layout.rs:127-141` `RULES` 以裸字符串 `"c1"`..`"growth"` 隐式耦合 `skill_catalog.json`。
- **Speculative Generality**
  - `src/components/SkillsBoard.tsx:7, 223`：新增并导出的 `OTHER` 常量在全仓无任何引用。
- **Divergent Change**
  - 当前未提交改动在 `src/App.tsx` 与 `src-tauri/src/commands.rs` 中混入 4 条独立主线（Phase C' K-01~K-04 修复、Escape/Pin/反馈自动消失、便签列表改版、Skills 分类看板），建议拆分为独立提交。

---

## 二、Spec（需求对齐）

> **对照依据**：`docs/feature-scan-and-dev-plan.md`（§2.2、§4、§5、§10）、`PLAN.md`（§2.7、§2.10、§2.14、§3）、`README.md`。  
> Phase C' 的 **K-01**（`src-tauri/src/shell.rs:145`、`src-tauri/src/main.rs:246`）、**K-02** `fWide`（`src-tauri/src/win_clip.rs:143`）与 **K-04**（`src-tauri/src/commands.rs:1128`、`src-tauri/src/main.rs:162`、`package.json:25`）主体符合 `docs/feature-scan-and-dev-plan.md` §10；但工作区同时混入多处未立项改动与 Spec 偏差。

### (a) Spec 要求或声称已修但缺失 / 回退

1. **主搜索聚合被删，且令 K-03 主搜索场景失效**
   - **Spec**：`docs/feature-scan-and-dev-plan.md:30, 49, 165` 与 `PLAN.md:124, 138, 147` 均要求主搜索聚合便签/剪贴板/Skills，`§10:193` 亦声称修复主搜索激活 Skill 行。
   - **现状**：`src/App.tsx:240-247` 从 `mergeRows` 移除了 `notes` / `skills` / `clips`，普通搜索不再返回三类结果（仅 `s ` 前缀可达 `skill`）。
2. **Skills 分组与打开 `SKILL.md` 入口缺失，且打破只读承诺**
   - **Spec**：`PLAN.md:138` 要求 A–F / G–M / N–T / U–Z 分组与 `O` 打开 `SKILL.md`；`README.md:56` 写明「技能数据只读」。
   - **现状**：`src/components/SkillsBoard.tsx:120-166` 改为业务分类并移除了行内打开按钮，`src/App.tsx:1331-1354` 也已移除 `O` 快捷键；`src-tauri/src/commands.rs:1017-1033` 新增写盘创建 `skills-layout.json`。
3. **便签键盘引导被删**
   - **Spec**：`PLAN.md:112-113`、`README.md:27, 30` 强调 `n ` 秒记及快捷键操作流。
   - **现状**：`src/App.tsx:2037-2042` 与 `src/components/NoteList.tsx:44, 141, 153` 移除了底栏快捷键、`n ` 空态指引与按钮快捷键标注。
4. **文档数据与基线漂移**
   - `README.md:34-43` 数据表未记录 `skills-layout.json`；
   - `docs/feature-scan-and-dev-plan.md:4, 41, 187` 仍记录 47 IPC / Rust 61 测，实际 diff 删 1 增 2 IPC 且新增 `skill_layout` 4 测（共 65 测）。

### (b) Spec 未要求的新增行为（Scope Creep）

1. **Skills 分类编排与两列卡片重设计**（Spec §4/§5 归属未开始的 Phase D.3）：新增 `src-tauri/src/skill_layout.rs`、`src-tauri/src/skill_catalog.json`（含个人私有备注 `:57`「已配 lrp、zhengtang」）、`src-tauri/src/skills.rs:29-304`、`src-tauri/src/commands.rs:974-1040`、`src/components/SkillsBoard.tsx` 全量重绘，以及视图动态撑高窗口 `set_view_height`（`src-tauri/src/shell.rs:638-658`、`src/App.tsx:369-371`）。
2. **顶栏「钉住」防失焦关闭**：`src/App.tsx:180, 681, 694, 1811-1824`。
3. **未记入 Spec / §10 的修补与 UI 调整**：Win32 `hide_native`（`src-tauri/src/win.rs:754-769`、`src-tauri/src/shell.rs:667`）、全局 `Escape` 监听（`src/App.tsx:758-767`、`src/components/ManageEntries.tsx:45-48`）、反馈定时淡出（`src/App.tsx:312-328`）、便签顶条与行操作常显（`src/components/NoteList.tsx:53-59, 113`）。

### (c) 实现有误或偏离 Spec

1. **Skills / K-03 索引坐标系错位**：`docs/feature-scan-and-dev-plan.md:193` 要求 `openSkillsView(initialIndex)` 保持选中，`src/App.tsx:267-274, 1283, 1332` 按过滤并 `sortSkills` 后的 `visibleSkills` 索引；但 `src/components/SkillsBoard.tsx:68` 给卡片赋 `(view?.skills ?? []).indexOf(skill)`（原始未排序未过滤索引），导致高亮、悬停、K-03 定位与 `Enter` 操作对象错位。
2. **`skills-layout.json` 落盘目录与声明分歧**：`src-tauri/src/skill_layout.rs:9` 注释称置于数据目录（`%LOCALAPPDATA%`），但 `src-tauri/src/commands.rs:993-996, 1021-1024` 取 `Store::snapshot_path().parent()`（常规模式落在 `%APPDATA%`）。
3. **`write_files` 未同时写文本**：`PLAN.md:143` 声明 `write_files` 同时写 `CF_HDROP + 文本`，但 `src-tauri/src/win_clip.rs:124-131` 仅写入 `CF_HDROP`。

---

## 三、Correctness & Security（正确性与安全）

### 1. Security Findings

- **Summary**：Findings: 0（无高置信度可利用漏洞）｜Risk Level: Low｜Confidence: High
- **结论**：No high-confidence vulnerabilities identified.
- **已核查安全面**：
  - **Win32 FFI**（`src-tauri/src/win.rs:760-769`、`src-tauri/src/win_clip.rs:124-150, 195-222`）：`hide_native` 仅对 Tauri 提供的 `HWND` 调用 `ShowWindow(SW_HIDE)`；`dropfiles_bytes` 为纯安全 Rust，`DROPFILES` 20 字节头与 UTF-16LE 偏移正确，`alloc_block`/`put_block` 检查空指针并在 `SetClipboardData` 失败时释放 `HGLOBAL`。
  - **文件 I/O 与外部程序启动**（`src-tauri/src/skill_layout.rs`、`src-tauri/src/commands.rs:988-1040, 1117-1135`）：`skills-layout.json` 路径固定在应用配置目录，不接受前端可控路径；`restart_app` 仅重启 `std::env::current_exe()`，无参数注入面。
  - **JSON → 内联样式**（`src/components/SkillsBoard.tsx:181`）：`category.color`/`background` 来自内嵌常量或本地配置文件，React 通过 `style.setProperty` 赋值，无法逃逸 CSS 声明或注入脚本，`src-tauri/tauri.conf.json:15` 的 CSP 亦阻断外域资源请求。
  - **前端 XSS 与依赖**：动态文本均走 React 默认转义，无 `dangerouslySetInnerHTML`/`eval`；`playwright-core` 移入 `devDependencies` 属于正向收口。

### 2. Correctness & Edge-Case Findings

#### Critical

##### [COR-001] 切到技能视图时 `place_window` 可能触发 `i32::clamp(min > max)` panic，导致 Release 版直接闪退
- **位置**：`src-tauri/src/shell.rs:24, 638-658, 691-699`（配合 `src-tauri/Cargo.toml:42` 的 `panic = "abort"`）
- **根因**：`set_view_height("skills")` 将窗口固定拉高到 `SKILLS_HEIGHT = 640.0`（逻辑像素）并调用 `place_window(&window)`。当物理高度 `640.0 * scale` 大于显示器工作区高度 `area.size.height` 时，`area.position.y + area.size.height as i32 - height < area.position.y`，`i32::clamp(min, max)` 直接 `panic!`；Release 下配置了 `panic = "abort"`，进程立即中止。`x.clamp` 在极窄/竖屏高 DPI 下存在相同风险。
- **复现场景**：常见笔记本配置（如 `1366×768 @ 125%` 或 `1920×1080 @ 175%`）中，切到「技能」标签即崩溃。
- **修复建议**：
  1. `place_window` 先保护上限：`let max_x = (area.position.x + area.size.width as i32 - width).max(area.position.x);`（`max_y` 同理）；
  2. `set_view_height` 按当前显示器工作区高度封顶目标高度，避免底部被任务栏截断。

#### High

##### [COR-002] `SkillsBoard.tsx` 索引坐标系与 `visibleSkills` 错位，且 `skillActive` 缺少重置与钳位
- **位置**：`src/components/SkillsBoard.tsx:52-72, 108, 191-197`；`src/App.tsx:267-274, 1331-1354`
- **根因**：`App.tsx` 按分组排序并过滤后的 `visibleSkills[skillActive]` 取值，但 `SkillsBoard.tsx:68` 给每张卡片赋的 `index` 是 `(view?.skills ?? []).indexOf(skill)`（后端按字母序排列的全量下标）；且 `App.tsx` 缺少对 `skillActive` 的 `query`/`skillGroup` 归零与越界钳位 `useEffect`。
- **复现场景**：打开技能页即高亮项与 `Enter` 复制项不一致；搜索过滤后悬停卡片写入越界下标，导致 `Enter`/`Ctrl+Enter`/`Ctrl+K` 全部无响应；切换分类或搜索后选中索引滞留越界。
- **修复建议**：`columns()` 按与 `visibleSkills` 相同的顺序递增分配扁平索引；`App.tsx` 补充 `query`/`skillGroup` 变化归零及 `skillActive` 越界钳位。

##### [COR-003] `skill_layout.rs` 未按约束将未知/空分类 ID 回退到 `"other"`，导致技能静默消失
- **位置**：`src-tauri/src/skill_layout.rs:46, 102-112, 153-176`；`src/components/SkillsBoard.tsx:59-71`
- **根因**：`entry_for()` 从未校验返回的 `category` 是否属于 `categories(layout)` 集合，也未过滤空字符串；而 `SkillsBoard.tsx:64` 仅渲染 `skill.category === category.id` 的项。
- **复现场景**：用户在 `skills-layout.json` 写错分类 ID、填 `""`，或自定义 `categories` 删改了内置 ID（如 `growth`），受影响技能从所有列消失，但仍留在 `visibleSkills` 中成为幽灵键盘项。
- **修复建议**：将不在 `categories(layout)` 集合内或为空白的 `category` 统一归一为 `OTHER`。

##### [COR-004] `skill_layout::write_starter` 强制清空 `category` 并丢弃所有非内置技能
- **位置**：`src-tauri/src/skill_layout.rs:199-223`
- **根因**：第 213 行 `stored.category = None` 配合 `skip_serializing_if = "Option::is_none"` 使生成文件不含任何 `"category"` 字段；第 214-217 行将不在 `skill_catalog.json` 中的新装/自建技能全部 `continue` 跳过；同时将内置文案硬拷贝落盘，后续升级 `skill_catalog.json` 文案会被旧文件永久遮蔽。
- **修复建议**：保留 `category: Some(...)` 并纳入全部扫描技能（初始文件可只写 `{ "category": "<id>" }` 以保持简洁且不锁死内置文案）。

##### [COR-005] `window` 级 `Escape` 监听绕过 React `stopPropagation`，破坏 `HotkeyRecorder` 与 `ActionMenu` 的 Esc 取消
- **位置**：`src/App.tsx:758-767, 1255-1258`；`src/components/HotkeyRecorder.tsx:98-105`
- **根因**：React 19 合成事件委托在 `#root`，`event.stopPropagation()` 只阻断 React 树内冒泡，无法阻断原生 `keydown` 冒泡到 `window`；`onEscape` 亦未检查 `event.defaultPrevented` 或 `actionMenu`。
- **复现场景**：在「设置 → 快捷键 → 按下录制（Esc 取消）」或 `Ctrl+K` 二级动作菜单中按 `Esc`，整个 QuickLaunch 窗口被直接隐藏。
- **修复建议**：在 `onEscape` 入口增加 `if (event.defaultPrevented) return;`（`HotkeyRecorder` 与 `onActionMenuKey` 均已调用 `event.preventDefault()`），或统一分层处理 `overlay` / `actionMenu` / 录制态。

##### [COR-006] `s <词>` 回车跳转技能面板时传入过滤后下标，`openSkillsView` 总是错选第 0 项
- **位置**：`src/App.tsx:267-274, 924-932, 1279-1284`
- **根因**：`s tdd` 回车时 `visibleSkills` 为过滤后的短列表（找到下标 `0`），紧接着 `openSkillsView` 执行 `setQuery("")` 和 `setSkillGroup("all")` 恢复全量列表，导致永远选中第 0 项。
- **修复建议**：在 `case "skill"` 中基于全量 `sortSkills(skillsView?.skills ?? [], skillsView?.categories ?? [])` 计算目标索引（同时比对 `name` 与 `plugin`）。

#### Medium

##### [COR-007] 便签行内「编辑」按钮实际打开只读预览 `Overlay` 而非 `NoteEditor`
- **位置**：`src/components/NoteList.tsx:125-135`；`src/App.tsx:1322-1327, 1946, 1973`；`src/components/Overlay.tsx:93-127`
- **根因与修复**：行内「编辑」按钮触发 `onOpen` → `openNoteFromList`（打开只读预览弹窗且弹窗无编辑入口）；应区分 `onEdit={openNoteEditor}` 与 `onOpen={openNoteFromList}`。

##### [COR-008] `filterSkills` 未搜索卡片展示的中文 `short` / `detail`
- **位置**：`src/components/SkillsBoard.tsx:29-38, 207-208`
- **根因与修复**：`haystack` 漏掉了 `skill.short` 与 `skill.detail`，导致搜索面板上可见的中文短句/详述反而无命中；将其拼入 `haystack`。

##### [COR-009] `.skill-card.is-active` 的 `visibility: hidden` 在悬停/选中时抹空描述与标签且未释放宽度
- **位置**：`src/styles.css:1510-1517, 1559-1564`
- **根因与修复**：行内操作按钮已移除但保留了隐藏规则，`visibility: hidden` 不释放布局空间，在「详细」模式下悬停/方向键选中卡片会让整段说明直接消失；移除该规则即可。

##### [COR-010] `restart_app` 在 `spawn` 失败后未恢复单实例锁，且新进程早于旧进程释放全局热键
- **位置**：`src-tauri/src/commands.rs:1128-1135`；`src-tauri/src/main.rs:155-165, 173-179`
- **根因与修复**：`guard.release()` 在 `cmd.spawn()` 之前执行，若 `spawn` 失败旧进程失去单实例保护；且旧进程热键在 `RunEvent::Exit` 中才释放，新进程可能抢先注册失败而降级备用热键。建议 `spawn` 前先注销热键，失败时恢复互斥量与热键。

##### [COR-011] `HotkeyState::apply` 在注销 `fallback` 热键之前调用 `sync_directs`，可能误判冲突
- **位置**：`src-tauri/src/shell.rs:148-155, 265-275`
- **根因与修复**：曾启用过 `fallback` 备用热键时，若某直达键恰好等于该组合键，会被尚未清理的 `fallback` 拦截；将注销 `fallback` 移至 `self.sync_directs()` 之前。

##### [COR-012] `win_clip.rs`：`write_files` 缺空列表/空路径保护，`read_files` 未校验 `DROPFILES.fWide` 与偏移下界
- **位置**：`src-tauri/src/win_clip.rs:96-150`
- **根因与修复**：`write_files(&[])` 或含 `""` 会写入畸形/截断的 `CF_HDROP`；`read_files` 未校验 `offset >= DROPFILES_SIZE` 及 `fWide`，遇到旧程序写入的 ANSI `CF_HDROP` 会解码乱码。建议过滤空串/拒绝空列表，并在 `read_files` 补齐偏移与 `fWide` 分支校验。

#### Low

##### [COR-013] `set_view_height` 双屏跨屏跳窗、快速隐显高度竞争、删分类后 `skillGroup` 卡空白
- **位置**：`src-tauri/src/shell.rs:580-586, 638-658`；`src/App.tsx:369-371, 692, 1925-1928`
- **说明**：`set_view_height` 调 `place_window` 按光标所在屏重定位，双屏下键盘 `Tab` 切页会瞬移窗口；快速隐藏再呼出可能保持 640px 高度；删除自定义分类后刷新会使 `skillGroup` 停留在已删 ID 呈空白。

##### [COR-014] `App.tsx` 轻微 Hook 依赖与文案残留
- **位置**：`src/App.tsx:354, 675, 1319, 1651`
- **说明**：`useEffect`（354、675）漏列稳定回调 `readSkills`；`activateRow`（1319）残留未用依赖 `copySkill`；搜索框 placeholder（1651 附近）仍写「搜索程序、命令、便签或技能…」，与已移除默认聚合的行为不一致。

*(注：经核对，Rust 与 TypeScript 间的 IPC `serde` 契约全部一致；`skills.rs` 的 `SkillCache::list` 每次调用均重新叠加最新 `skill_layout::load`，不会受 300s 扫描缓存阻塞。)*

---

## 总结

- **Standards**：2 项硬违规 + 7 处代码异味（最严重：硬编码浅色内联样式破坏深色主题规范 & 6 个文件 CRLF 违背 `.gitattributes`）。
- **Spec**：10 项发现（最严重：主搜索聚合被移除导致 K-03 主搜索场景失效，且 `SkillsBoard` 索引坐标系与 K-03 规格错位）。
- **Correctness & Security**：0 项高置信安全漏洞，14 项正确性缺陷（最严重：`COR-001` `set_view_height("skills")` → `place_window` 的 `i32::clamp` 在 `panic = "abort"` 下可触发 Release 版直接闪退）。
