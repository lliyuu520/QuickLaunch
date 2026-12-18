# 文字转二维码：功能设计

> **状态**：**Phase 1 + Phase 2 已实现**（2026-12-15）
> **v2 变更**：并入 agy 独立复核（第 9 节），修正了 v1 的窗口几何错误、前端库中文编码风险、`<a download>` 可行性判断、便签片段无法在前端展开、剪贴板文件条目漏过滤五处硬伤；技术路线由「纯前端生成」改为「后端 Rust 生成矩阵」。
> **性质**：在现有启动器里新增"把一段文字变成二维码"的能力，遵循项目既有约束（不引入 Node 常驻运行时、纯本地、最小改动、避免投机性抽象）。

---

## 0. 一页结论

| 维度 | 结论 |
| :--- | :--- |
| 入口 | ① 剪贴板/便签/网址入口的 `Ctrl+K` 动作菜单加一项「生成二维码」；② 剪贴板与便签的**行内**加一个 24px 图标按钮（鼠标可见入口，不占文字按钮宽度）；③ 现有文本/便签 Overlay 页脚加「二维码」按钮；④ Phase 2 加 `qr <文本>` 搜索前缀 |
| 呈现 | Overlay 新增 `kind: "qr"`，**左右分栏**：左 260px 白底二维码（单个 `<path>`），右为可滚动原文 + 字节数/版本提示 + 操作按钮。**不做**竖向堆叠（420px 窗口放不下，见 §3.3） |
| 生成 | **后端 Rust `qrcode` 0.15**（`default-features = false`）出矩阵，复用已有 `image 0.25` 编 PNG。前端只负责把矩阵画成 SVG |
| 后端改动 | 新增 `src-tauri/src/qr.rs` + 4 个 IPC：`build_qr` / `build_note_qr` / `copy_qr_image` / `save_qr_png` |
| 持久化 | **不新增任何设置项**。纠错级别默认 `M`，容量不足时自动降级 `L`；尺寸随分栏固定 |
| 关键风险 | 420px 窗口高度、Overlay 焦点穿透、复制未 `mark_own_write` 污染剪贴板历史 —— 三处均有明确规避（§6、§9.2） |

---

## 1. 功能定位与入口

### 1.1 用户场景

用户手里有一段文本（网址、Wi-Fi 配置、一段中文备注、一串数字），想用手机扫走，或者想把它作为一种图片发到微信/飞书/文档里。三条典型路径：

1. 文本在剪贴板历史里（刚复制过）→ 对那条记录出二维码。
2. 文本在便签里 → 对便签出二维码（例如把一段配置发到手机）。
3. 已经在主搜索框里敲了 / 粘了这段文字 → 就地生成（`qr ` 前缀）。

### 1.2 入口形态对比

| 形态 | 优点 | 缺点 | 结论 |
| :--- | :--- | :--- | :--- |
| A. 任意文本自动内联出行（像计算器） | 复用 `mergeRows` 置顶机制（`commands.ts:323`） | 每敲一个字都多一行，干扰排序；计算器能内联是因为它**有确定语义**（表达式可求值），任意文字没有 | ❌ 不采用（只保留 `qr ` 显式前缀） |
| B. 动作菜单（`Ctrl+K`） | 与"存为便签""格式化 JSON"同构（`App.tsx:1120-1168` `entryActions`、`:1170-1238` `clipActionsFor`） | 动作菜单**没有鼠标触发按钮**（`App.tsx:1496-1500`：只有 `Ctrl+K` 或空输入时 `→`），单独用它等于逼鼠标用户记快捷键 | ⚠️ 仅作键盘入口 |
| C. 行内图标按钮 | 鼠标真实可用；`ClipList.tsx:188-189` 注释明确"让鼠标用户不必猜"，`App.tsx:2182` 便签底栏也提示"点行内的按钮" | 需控制宽度（见下） | ✅ **鼠标主入口** |
| D. 现有 Overlay 页脚按钮 | 零宽度成本，贴合"先看全文 → 顺手转码" | 只覆盖已打开预览的场景 | ✅ **补充** |
| E. 独立页签 | — | 要动 `View`（`App.tsx:71`）、`cycleView`（`:1056`）、`ShowMode`（`shell.rs:631`）与高度表 | ❌ 不采用 |
| F. `qr <文本>` 前缀 | 与 `n `/`c `/`s ` 一致，专门生成无歧义 | 要记前缀 | ✅ Phase 2 |

**推荐组合：C + D + B + F。**

**宽度核算（代码事实 + 估算）**：窗口 600px（`shell.rs:18`），剪贴板行现有 **5 个文字按钮**（粘贴/复制/存为便签/固定/删除，`ClipList.tsx:190-242`），合计已占约 220px。再加一个文字按钮会明显挤压预览区，**因此加 24×24 的图标按钮**（参照 `styles.css:355-367` 的 22px `.pin-button`，带 `title="生成二维码"`），只占约 26px。便签行现有 4 个文字按钮（`NoteList.tsx:115-163`，且 `is-visible` 常驻），余量更足。

### 1.3 需要覆盖的源（含过滤条件）

| 源 | 入口位置 | 取哪段文本 | 过滤条件 |
| :--- | :--- | :--- | :--- |
| 剪贴板文本 | `clipActionsFor`（`App.tsx:1170-1238`）+ `ClipList` 行内 | `item.text` | `item.kind === "text" && !item.files?.length && item.text?.trim()`。**注意**：Explorer 复制的文件条目是 `kind === "text"` + `files` 非空（`src/lib/types.ts` `ClipItem.files`），只判 `kind` 会把一列文件路径做成二维码 |
| 便签 | `noteActionsFor`（`App.tsx:1231` 附近）+ `NoteList` 行内 | **后端** `notes::expanded_content()` 展开后的内容 | 便签非空 |
| 网址入口 | `entryActions`（`App.tsx:1120-1168`） | `entry.target` | 仅 `entry.kind === "url"`；程序/文件夹/文件不出现 |
| 主搜索输入 | `qr ` 前缀 | 前缀后全部文本 | 非空白（Phase 2） |

> **便签片段为什么必须走后端**（agy 复核 #4，已核实）：`{date}` / `{time}` / `{clipboard}` 的展开只在 `notes::expanded_content`（`notes.rs:496-500`）里有实现，`{clipboard}` 还要读系统剪贴板；前端 `src/lib/notes.ts:76-78` 只有 `hasSnippets` 检测，**没有展开函数**，也没有静默读系统剪贴板的能力。因此便签路径传 `noteId` 给后端，由后端展开。

---

## 2. 技术选型

### 2.1 前端生成 vs 后端生成

| 维度 | 前端 `qrcode-generator` 2.0.4 | 后端 Rust `qrcode` 0.15 |
| :--- | :--- | :--- |
| 体积 | 未打包约 540KB 源码（`npm view` 包元数据），gzip 后约 5–15KB | release 已 `lto/codegen-units=1/opt-level="s"/strip`（`Cargo.toml:38-43`），实增约几十 KB（估算） |
| 中文/Emoji | **默认按 ISO-8859-1 单字节处理，中文会被截断成乱码**（推断：库默认 `stringToBytes` 行为，未逐行验证 2.0.4）。必须显式用 `TextEncoder` 喂字节 | 原生 `&[u8]` / UTF-8，无此坑 |
| 导出 PNG | SVG → blob URL → Image → Canvas → `toBlob` → 还要传给后端写盘（见 §5.3） | 矩阵直接写 `image::GrayImage`/`RgbaImage` 编码 PNG，**一步到位** |
| 复制图片进剪贴板 | 前端 `navigator.clipboard.write` 受限，且会触发剪贴板历史重复录制 | 复用 `win_clip.rs` 的 CF_DIB + PNG 双格式写入（`:284-307`），配 `clipboard::store().mark_own_write()`（`clipboard.rs:611`）**不污染历史** |
| 便签片段展开 | ✗（见 §1.3） | ✓ `notes::expanded_content` |
| 测试 | vitest + `jsqr`（devDep）做 round-trip | `#[cfg(test)]` + `rqrr`（devDep）解码 round-trip |

**结论：后端 Rust `qrcode` 统一出矩阵与 PNG。** 一个算法只写一处，同时收口"中文 UTF-8、便签片段、复制不污染历史、安全另存"四个问题。前端仍保留"矩阵 → SVG 单 `<path>`"这一步（纯函数，可单测）。

### 2.2 参数

| 参数 | 默认值 | 说明 |
| :--- | :--- | :--- |
| 纠错级别 | `M`；容量不足自动降 `L` | 不开放给用户（理由见 §4.2） |
| 边长 | 左栏 260 CSS px（含 4 模块静区） | 随布局固定，不做设置 |
| 静区 | 4 模块，画在白底卡片内 | QR 规范要求 ≥4 |
| 前景/背景 | `#000` / `#fff`，深色主题也强制 | 反色码部分扫码器不支持 |
| 编码模式 | 由 `qrcode` crate 按内容自动选择（数字/字母数字/字节） | — |

### 2.3 渲染：单个 `<path>`，不是逐格 `<rect>`

版本 30+ 的码有 137² 以上模块，半数暗块 ≈ 9000+ 个 `<rect>`：React 渲染卡顿，且 150% 非整数缩放下相邻 `<rect>` 边缘会产生亚像素白缝，降低对比度甚至影响扫码（推断）。

做法：所有暗模块合并成一个 `<path d="M{x} {y}h1v1h-1z…" />`（可按行合并连续暗块为 `h{run}`），配合 `shape-rendering="crispEdges"`、整数 `viewBox="0 0 N N"`，白底 `<rect>` + 暗块 `<path>` 恒为 2 个节点。纯函数放 `src/lib/qrSvg.ts`，可单测。

---

## 3. 交互流程

### 3.1 生成

```
选中一条文本（剪贴板 / 便签 / 网址入口）
  → 点行内「二维码」图标按钮，或 Ctrl+K 菜单选「生成二维码」
  → Overlay 打开：左侧二维码（260px），右侧原文预览与按钮
```

### 3.2 Overlay 内部操作

| 操作 | 鼠标 | 键盘 |
| :--- | :--- | :--- |
| 复制图片到剪贴板（可直接粘进微信） | 「复制图片」按钮 | `Ctrl+Enter` |
| 另存为 PNG | 「另存为…」按钮 | `Ctrl+S` |
| 复制原文 | 「复制原文」按钮 | — |
| 关闭 | 「关闭」按钮 | `Esc` |

> **不设 `Space` 放大**（agy 复核 #2、#5，已核实）。现有 `Overlay` 在 `onMouseDown` 里 `preventDefault()`（`Overlay.tsx:49-52`），**焦点故意留在底层搜索框**；`App.tsx:1486` 的 `if (overlay) return` 又让底层键盘处理提前退出。于是未拦截的 `Space`/字母键会直接打进底层 `<input>` 改写 query。QR Overlay 必须在**捕获阶段**吞掉除 `Esc` 外的所有按键（或把焦点移入 Overlay 并在关闭时 `requestAnimationFrame(focusInput)` 恢复）。同理，v1 里"点遮罩关闭""`Enter` 复制"两条与现状不符：现有 Overlay 没有遮罩点击处理，且 `Enter` 的单键语义被底层占用。
>
> **反馈放在 `QrView` 内部**（agy 复核 #6）：现有 `feedback` / `clipFeedback` banner 渲染在底部且 Overlay 是 `z-index: 30`（`styles.css:403,1337`），会被半透明遮罩压在下面看不清。按钮点完就地变成「已复制 ✓」这类内联提示，不依赖底层 banner。

### 3.3 为什么必须左右分栏（v1 的硬伤）

420px 窗口的可用高度（代码事实 + 估算）：

```
窗口 420（shell.rs:20，main.rs:300）
− .frame 上下边框 2
− .overlay padding 32（styles.css:1334）
= .overlay-card 最大 386
− head/foot 各约 43（styles.css:1352-1361）+ body 上下 padding 20（:1383-1388）
= .overlay-body 无滚动净高约 278
```

竖向放"原文预览 + 240 二维码"就要 290+，已经出滚动；320 更是必被裁断。现有 `.overlay-image` 自己也压到 `max-height: 300px`（`styles.css:1402-1406`），说明这个高度是既有约束。

**结论**：左栏 260px 码 + 右栏约 250px 原文与按钮，竖向刚好放得下，不需要改 `ShowMode` 或窗口高度。若长文本需要更大尺寸，Phase 3 再考虑借用 640（`SKILLS_HEIGHT`，`shell.rs:22`）临时加高。

### 3.4 `qr ` 前缀（Phase 2）

- 输入 `qr ` 开头 → 置顶一行「生成二维码」，score 98（calc 100 / quicklink 99 之下）。
- **与快捷链接的冲突**：若用户配了关键词为 `qr` 的快捷链接，`quicklink` 的 99 会压过 `qr` 的 98。命中 `qr ` 前缀时应**不构造 quicklink 源**（照 `App.tsx:295-298` 现有的 `noteMode || skillMode || prefix` 短路写法）。
- **不要接进 `matchPrefix`**（`App.tsx:136-146`）：它不该改写 `searchText`，否则会改变 `n `/`s `/`c ` 之外的搜索语义。
- 文本为空/纯空白时不出该行。

---

## 4. 数据与状态

### 4.1 不持久化生成结果

二维码是原文的可逆编码，存了等于重复存原文；剪贴板历史已有敏感内容启发式过滤，多存一份只是扩大落盘面；项目也从未有"生成物历史"（计算器结果同样不存）。

### 4.2 不新增设置项（推翻 v1）

v1 计划在 `AppSettings` 加 `qrEcc` / `qrSize` 并在设置页加一节。**取消**：
- 设置页已有 6 个 Tab（`Settings.tsx:18-27`），为低频功能加第七节不划算；
- `qrSize` 在固定宽度窗口里应由布局决定，不是用户偏好；
- 纠错级别默认 `M`、不够自动降 `L`（容量 2331 → 2953 字节），比让用户去翻设置更省事。

Phase 1/2 **不改** `AppSettings`、`types.ts` 的设置类型、`Settings.tsx`。

---

## 5. 模块划分与接口

### 5.1 后端

```rust
// src-tauri/src/qr.rs
pub struct QrMatrix { pub size: usize, pub version: u8, pub ecc: QrEcc, pub modules: Vec<bool> }

/// 默认 M；容量不足降 L；仍不足返回中文错误。
pub fn build(text: &[u8]) -> Result<QrMatrix, String>;
/// 复用已有 image 0.25（png feature），含 4 模块静区与像素放大。
pub fn to_png(matrix: &QrMatrix, scale: u32) -> Result<Vec<u8>, String>;
```

```rust
#[tauri::command] pub fn build_qr(text: String) -> Result<QrResult, String>;
#[tauri::command] pub fn build_note_qr(note_id: String) -> Result<QrResult, String>;   // notes::expanded_content
#[tauri::command] pub fn copy_qr_image(text: String) -> Result<(), String>;           // 写剪贴板 + mark_own_write
#[tauri::command] pub async fn save_qr_png(window: tauri::WebviewWindow, text: String) -> Result<Option<String>, String>;
```

- `QrResult { size, version, ecc, modules, bytes, text }`，`modules` 为行优先 `"0"/"1"` 串（最大版本 40 约 31KB，IPC 开销可忽略）。
- `save_qr_png` 用 `tauri_plugin_dialog` 的 `save_file`（**不是** `pick_file`），`set_parent(&window)` + `set_file_name("qr.png")` + PNG 过滤器；路径由用户在原生对话框确认，**前端无法传路径**，不存在任意路径写盘风险。
- `copy_qr_image` 的写图逻辑：把 `win_clip.rs` 里 `write_image_dib`（`:284-307`）的"从文件读"抽成接收内存 `RgbaImage` 的 `write_rgba_dib`，不复制一套 DIB 代码。

### 5.2 前端

| 文件 | 职责 |
| :--- | :--- |
| `src/lib/qrSvg.ts` | **[新增]** 矩阵串 → 单 `<path>` 的纯函数 + 内联单测 |
| `src/components/QrView.tsx` | **[新增]** 左右分栏：左白底 SVG，右原文预览、版本/字节/降级提示、三个按钮、按钮内联反馈 |
| `src/lib/api.ts` | 加 `buildQr` / `buildNoteQr` / `copyQrImage` / `saveQrPng` 四个封装 |
| `src/lib/types.ts` | 加 `QrResult` 与 `QrEcc` |

### 5.3 另存为 PNG：为什么走后端（推翻 v1）

v1 说"`toBlob` + `<a download>` 由 WebView2 弹系统另存框"。**三处不成立**：

1. `pick_path` 调的是 `pick_file`（`commands.rs:280-307`），**只能选已存在的文件**，连"选一个新保存位置"都做不到；capabilities 只有 `dialog:allow-open`（`capabilities/main.json`），也没有 `tauri-plugin-fs`。
2. 当前 CSP 里没有 `blob:`（`tauri.conf.json:15`），`img-src 'self' data: …` 会拦掉 blob URL 的 `Image` 加载。
3. WebView2 对 `<a download>` 的默认行为是**静默存到 Downloads 并弹 Edge 下载气泡**，不是"另存为"对话框（推断），在 600×420 无边框置顶窗口里体验割裂。

**改为**：后端 `save_qr_png` 用原生 `save_file` 对话框 + 后端直接写盘。好处：不动 CSP、不加 capabilities、置顶窗口上的原生对话框由 `set_parent` 保证压在窗口之上；且 `overlay !== null` 时前端已 `setPanelOpen(true)`（`App.tsx:755-757`），弹对话框不会触发失焦隐藏。

---

## 6. 边界与风险

| 项 | 处理 |
| :--- | :--- |
| **超长文本** | 不硬编码字节阈值（会误拒纯数字/大写串）。以 crate 实际编码为准：试 `M` → 失败试 `L` → 仍失败返回「内容太长，单个二维码放不下（约 N 字节）」。不做多码分段 |
| **空 / 纯空白** | 不出现入口 / 菜单项置灰 |
| **剪贴板文件条目** | `files?.length` 非空即排除（见 §1.3） |
| **便签 `{clipboard}`** | 后端展开，等同"复制（展开片段）"的语义 |
| **深色主题** | 白底卡片 + 4 模块静区**在 SVG 内部**，不依赖父容器留白；不做反色码 |
| **敏感内容** | 不自动脱敏（脱敏会破坏"编码原文"的语义）。落盘两处风险已堵：① 复制图片走 `mark_own_write`，不会作为图片历史落进 `clipboard-images/`；② 不提供"生成物历史"。`qr <敏感词>` 关闭后输入框仍留原文，与现有 `n ` 行为一致，不额外处理 |
| **150% DPI** | 单 `<path>` + `crispEdges` + 整数 viewBox；PNG 导出按 2× 像素放大 |
| **取消保存** | `save_qr_png` 返回 `Ok(None)`，前端不报错 |

---

## 7. 测试

### 7.1 Rust（`src-tauri/src/qr.rs` 的 `#[cfg(test)] mod tests`）

`[dev-dependencies] rqrr`（纯 Rust 解码，不进生产包）做端到端 round-trip：

| 用例 | 断言 |
| :--- | :--- |
| URL | 解码 == 原文 |
| 中文 UTF-8 | 解码 == `你好世界，测试二维码`（**注意 `\u4f60\u597d…` 这类是 JSON/字符串转义，不是乱码**） |
| Emoji + 换行 | `🚀 Wi-Fi\n密码123` 解码一致 |
| 需降级的长文本（约 2500 字节） | `ecc == L`，解码一致 |
| 超 L 级上限 | 返回可读中文错误，不 panic |
| PNG | 以 `\x89PNG\r\n\x1a\n` 开头，尺寸 == `(size + 8) * scale` |

### 7.2 前端内联 vitest（不新建 `*.test.ts`）

| 用例 | 断言 |
| :--- | :--- |
| `qrSvg` | 输出含 `viewBox`、尺寸 = `size + 8`、1 个白底 `<rect>` + 1 个 `<path>`，节点数不随版本增长 |
| `mergeRows` 含 `qr`（Phase 2） | 排在 entry 与 quicklink 之前；纯空白不出行；`rowDomId` == `result-qr` |
| 条目过滤 | `canBuildQr(clip)`：纯文本 true；图片 false；`files` 非空 false；空白 false |

> 快照断言**不能**替代解码 round-trip：写错编码模式时快照会把错码固化成绿灯。核心正确性靠 7.1 的 Rust round-trip。

### 7.3 真机验收

- 150% 缩放，深/浅主题各扫一次：中文、Emoji、长链接（版本 > 15）；
- 「复制图片」后直接 `Ctrl+V` 进微信/画图，且该二维码**不出现在剪贴板历史**；
- 「另存为」弹出系统对话框、压在主窗口之上；取消保存不隐藏窗口、不报错；
- Overlay 打开时按 `Space`/字母/`Enter`，底层搜索框内容不被改写；`Esc` 关闭后焦点回到原处。

---

## 8. 实施拆分

### Phase 1：闭环（核心）

| 文件 | 改动 |
| :--- | :--- |
| `src-tauri/Cargo.toml` | 加 `qrcode = { version = "0.15", default-features = false }`；`[dev-dependencies]` 加 `rqrr` |
| `src-tauri/src/qr.rs` | **[新增]** `build` / `to_png` / round-trip 单测 |
| `src-tauri/src/win_clip.rs` | 抽 `write_rgba_dib` 供 `copy_qr_image` 复用 |
| `src-tauri/src/commands.rs` | 四个命令（`build_qr` / `build_note_qr` / `copy_qr_image` / `save_qr_png`） |
| `src-tauri/src/main.rs` | `mod qr;` + `invoke_handler` 注册（`:100-152`） |
| `src/lib/types.ts` / `src/lib/api.ts` | `QrResult`、四个封装 |
| `src/lib/qrSvg.ts` | **[新增]** 矩阵 → 单 path + 内联单测 |
| `src/components/QrView.tsx` | **[新增]** 左右分栏 + 内联反馈 |
| `src/components/Overlay.tsx` | `kind: "qr"`；**捕获阶段吞键**；clip/note 页脚加「二维码」按钮 |
| `src/components/ClipList.tsx` / `NoteList.tsx` | 行内 24px 图标按钮 |
| `src/App.tsx` | `clipActionsFor`（按 §1.3 过滤）、`noteActionsFor`、`entryActions`（仅 url）加「生成二维码」；接 Overlay |
| `src/styles.css` | QR 分栏布局、白底卡片、紧凑图标按钮 |

验收：`cargo test` / `npm run build` / `npm test` 通过；7.3 清单走一遍。

### Phase 2：`qr ` 前缀 + 文档

| 文件 | 改动 |
| :--- | :--- |
| `src/lib/commands.ts` | `RowSources.qr`、`ListRow`、`TYPE_ORDER.qr = 0`、`rowDomId`、内联单测 |
| `src/components/ResultList.tsx` | `QrRow`（照 `CalcRow` `:207-221`） |
| `src/App.tsx` | `qr ` 解析（不进 `matchPrefix`）、命中时压制 quicklink、回车打开 QR Overlay |
| `README.md` | 使用说明补入口与 `qr <文本>` |

### 明确不做

`AppSettings` / 设置页新增项、放宽 CSP、`capabilities/main.json` 加权限、多码分段、反色码、生成物历史。

---

## 9. agy 独立复核

### 9.1 怎么跑通的

`agy --mode plan -p` 默认在只读探查时报 `command` 权限错误（headless 无法弹窗授权）。首轮用 `--dangerously-skip-permissions` 被否，改用**会话级只读白名单**（`--settings` 内联 JSON，不落盘）：

```bash
agy --settings .agyreview/agy-allow.json --mode plan --print-timeout 20m -p="请阅读 .agyreview/qr-design-prompt.md …"
```

`.agyreview/agy-allow.json` 只允许 `git status|diff|log`、`ls`、`cat`、`findstr`、`rg`、`grep`、`head`、`tail`、`wc`、`sed`、`awk`、`pwd` 等只读命令，配合 `--mode plan` 双保险；`.agyreview/` 已进 `.gitignore`。实测单条 `command(git status)` 白名单在 headless 下可通过。复核原文留在 `.agyreview/qr-design-out.md`（未入库）。

### 9.2 逐条裁决

| # | agy 指出 | 核实结果 | 裁决 |
| :--- | :--- | :--- | :--- |
| 1 | `qrcode-generator` 默认 ISO-8859-1，中文乱码 | 库的默认编码未逐行验证，但"前端库默认编码未必 UTF-8"是真实风险 | **采纳（结论）**：改用后端 Rust `qrcode`，从根上绕开 |
| 2 | 420px 窗口竖向放不下 320px 码 | **成立**：按 `shell.rs:20`、`styles.css:1334-1388` 算出 body 净高约 278px，且 `.overlay-image` 自限 300px | **采纳**：改左右分栏，左 260px；删除"点一下切 320" |
| 3 | 剪贴板文件条目是 `kind === "text"` + `files` 非空 | **成立**（`types.ts` `ClipItem.files`；`ClipList.tsx:335`） | **采纳**：过滤条件补 `!files?.length` |
| 4 | 便签片段前端无法展开 | **成立**：展开只在 `notes.rs:496-500`，`notes.ts` 只有 `hasSnippets` | **采纳**：便签走后端 `build_note_qr` |
| 5 | Overlay 焦点在底层 input，`Space` 会写进搜索框；现无点遮罩关闭 | **成立**（`Overlay.tsx:49-52`、`App.tsx:1486`） | **采纳**：捕获阶段吞键；删除 `Space` 放大与遮罩关闭 |
| 6 | `clipFeedback` 会被遮罩压住；前端写剪贴板不 `mark_own_write` | **部分成立**：反馈 banner 渲染在底部且 Overlay `z-index: 30`（`styles.css:403,1337`）；`mark_own_write` 仅 `clipboard.rs:611` 定义、`notes.rs:506`、`commands.rs:723` 调用 | **采纳**：反馈放进 `QrView` 内部；复制统一走后端并 `mark_own_write` |
| 7 | 不该加 `qrEcc` / `qrSize` 设置项 | 同意，M→L 自动降级更省事 | **采纳**：取消 v1 的 Phase 2 设置项 |
| 8 | 不能用字节阈值判容量，应按库实际结果 | 成立（数字/字母数字模式容量差异很大） | **采纳**：试 M → 试 L → 报错 |
| 9 | 逐格 `<rect>` 节点爆炸 + 150% 亚像素缝 | 成立（版本 30+ 上万节点） | **采纳**：单 `<path>` + `crispEdges` |
| 10 | `save_qr_png` 用原生 `save_file`，路径不传前端 | 与 §5.3 结论一致，且更安全 | **采纳** |
| 11 | `entryActions` 漏了网址入口 | 确实漏了，`entry.kind === "url"` 加一项很顺手 | **采纳**（范围小、可逆、当场可验证） |
| 12 | 复制图片必须 `mark_own_write`，否则二维码 PNG 会落进 `clipboard-images/` | 成立（`clipboard.rs` 有图片落盘目录） | **采纳** |
| 13 | "复制图片"应是 Phase 1 而非 Phase 3 | 同意：`win_clip` 已具备能力，用户"发到微信"是主场景 | **采纳** |
| 14 | 快捷链接 `qr` 关键词会压过前缀行（99 > 98） | 成立（`commands.ts:335-341`） | **采纳**：命中前缀时不构造 quicklink |
| 15 | 行内按钮现状：`ClipList` 5 个文字按钮、`NoteList` 常驻 | **成立**（`ClipList.tsx:190-242`、`NoteList.tsx:115-163`） | **采纳**：加 24px 图标按钮 |
| 16 | 复核输出里出现 `\u4f60\u597d`，说明中文有问题 | `\u4f60\u597d` 是 **JSON/字符串转义**，不是乱码；该行显示的文本本身正常 | **驳回**：属转义显示，不需要处理 |

### 9.3 仍保留的分歧（交给你定）

- **范围控制**：agy 要 Phase 1 就把"复制图片 + 另存 PNG + 四个入口"一次做完。我的判断是可行（后端能力已齐），代价是 Phase 1 改动面比 v1 大一倍。若你想先看效果，可把 `copy_qr_image` / `save_qr_png` 挪到 Phase 1b —— 但**不建议**回退到前端 `<a download>`。
- **260px 是否够**：260px 在版本 ≤15 时很好扫，版本 20+ 偏紧。我按"长文本提示另存/复制图片"处理；若你希望默认就大，改成打开浮层时临时把窗口加高到 640 是备选（要动 `ShowMode`）。


---

## 10. 实现记录（2026-12-15，Phase 1）

已按本设计落地 Phase 1，`cargo test` 81 passed、`npm test` 50 passed、`npm run build` 通过。

| 文件 | 实际改动 |
| :--- | :--- |
| `src-tauri/Cargo.toml` | `qrcode = { version = "0.15", default-features = false }`；`[dev-dependencies] rqrr = "0.10"` |
| `src-tauri/src/qr.rs` | 新增：`build`（M → L 降级）、`to_png`（4 模块静区 + 放大）、`result_for`、`scale_for`；8 项单测（URL/中文/Emoji/长文本降级/超限/PNG 魔数与尺寸/静区与模块颜色/版本尺寸） |
| `src-tauri/src/win_clip.rs` | `write_image_dib` 抽成 `write_rgba_dib`（接收内存 `RgbaImage`），原函数复用 |
| `src-tauri/src/commands.rs` | `build_qr` / `build_note_qr` / `copy_qr_image` / `copy_qr_text` / `save_qr_png` 五个命令；`save_qr_png` 用 `save_file` + `set_parent`，返回 `Option<String>` |
| `src-tauri/src/main.rs` | `mod qr;` + 五个命令注册 |
| `src/lib/types.ts` | `QrEcc`、`QrResult` |
| `src/lib/api.ts` | `buildQr` / `buildNoteQr` / `copyQrImage` / `copyQrText` / `saveQrPng` |
| `src/lib/qrSvg.ts` | 新增：矩阵 → 单 `<path>`（按行合并连续暗块）+ `canBuildQr`；4+1 项内联测试 |
| `src/components/QrView.tsx` | 新增：260px 白底码 + 原文预览 + 元信息 + 三按钮 + 内联状态；`Ctrl+S` 另存、`Ctrl+Enter` 复制原文（均走捕获阶段） |
| `src/components/Overlay.tsx` | `kind: "qr"`（label/text/noteId）；QR 模式捕获阶段吞掉除 Esc 外全部按键；clip/note 页脚加「二维码」按钮 |
| `src/components/ClipList.tsx` | 新增 `QR_GLYPH` 图标；文本且非文件行出现 26px 图标按钮（`canBuildQr` 过滤） |
| `src/components/NoteList.tsx` | 行内加同款图标按钮 |
| `src/App.tsx` | `openQr` / `openNoteQr`；`clipActionsFor`、`noteActionsFor`、`entryActions`（仅 url）加「生成二维码」；`ClipList`/`NoteList` 接 `onQr`；Overlay 接 `onOpenQr`/`onOpenNoteQr`/`onCopyText` |
| `src/styles.css` | `.qr-view` 左右分栏、`.qr-card .overlay-body` 固定 282px、`.button.icon-only` 紧凑图标 |

**与设计的实际差异**（实现时发现，均属小改动）：

1. **多了一个 `copy_qr_text` 命令**：§9.2 #6 要求"复制统一走后端并 `mark_own_write`"，但设计只列了 `copy_qr_image`。补了文本版（`commands.rs` 加 5 行），前端 `Ctrl+Enter` 与「复制原文」都走它。
2. **`QrView` 用 `encodedRef` 稳定回调**：父层 `onEncoded` 是内联箭头，放进加载 effect 依赖会导致状态行变化时重复请求二维码。已用 ref 隔离，依赖只留 `[noteId, text]`。
3. **`QrView` 的 `onEncoded` 回传**：后端展开便签片段后的"实际编码文本"要回传给 Overlay 供 `Ctrl+Enter` 用；加了 `onEncoded` prop。
4. **`qr-card .overlay-body` 固定 282px**：防止 260px 码产生滚动条（`.overlay-body` 默认 `flex:1 + overflow:auto`）。

**仍未做**：Phase 2 的 `qr ` 搜索前缀（`commands.ts` / `ResultList.tsx` / `App.tsx` 解析）、`README.md` 使用说明、真机验收（150% DPI、手机实扫、另存对话框压顶）。

**未验证项**：真机（本机 GUI 验收未做——按惯例应走 debug 构建 CDP；`save_qr_png` 的原生对话框在置顶窗口上的表现需要实机确认）。

### 10.1 后续调整（2026-12-15，用户要求）

用户要求：**剪贴板 / 便签 / 技能 三个视图与二维码都不要顶栏 tab，改成输入调用**。

| 文件 | 改动 |
| :--- | :--- |
| `src/App.tsx` | 删除顶栏 `.view-switch` 四个 tab；改为一个只读的 `.view-name`（当前视图名，鼠标不可点）；新增 `backToSearchView`：子视图里按 `Esc` 先回启动视图，再按才隐藏窗口；新增 `QR_PREFIX = /^qr\s+(.*)$/is` 单独解析（不接进 `matchPrefix`，不改写 `searchText`）；`qr` 行进入 `mergeRows` 的 `RowSources.qr`（score 98），命中时不构造 `quicklink`；`activateRow` 的 `case "qr"` 调 `openQr`；placeholder 提示补 `qr 生成二维码` |
| `src/lib/commands.ts` | `ListRow` 加 `{ type: "qr"; text }`、`rowDomId` 返回 `result-qr`、`RowSources.qr`、`TYPE_ORDER.qr = 0`、`mergeRows` 推 qr 行；内联测试加一条 |
| `src/components/ResultList.tsx` | 加 `QR_GLYPH` 与 `QrRow`（标题「生成二维码」、副标题原文、meta「二维码」） |
| `src/styles.css` | 删 `.view-switch` / `.view-tab`，加 `.view-name` |
| `README.md` | 「顶栏页签」那条改成「视图靠输入调用」，前缀说明补 `qr ` |

**输入调用入口（无需 tab）**：
- 剪贴板 / 便签 / 技能：启动视图里输入 `剪贴板历史` / `快捷便签` / `Skills 速查` 回车（`BUILTIN_COMMANDS`，原有能力，未改动）；或 `c ` / `n ` / `s ` 前缀；
- 二维码：动作菜单 / 行内图标（Phase 1）之外，新增 `qr <文本>` 置顶行，回车打开 QR 浮层；
- 回启动视图：`Esc`（先回启动，再按才隐藏窗口）。

**未验证**：无 tab 后的真机观感、`Esc` 先回启动的实机行为（按惯例交给你实机点一下）。
