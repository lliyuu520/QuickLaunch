# QuickLaunch

个人用的 Windows 11 快捷启动器：快速启动、剪贴板历史、搜索（含内联计算器、快捷链接、Skills 速查）、快捷便签。纯本地、无账号、无常驻 Node 运行时。

技术栈：Tauri 2.13 + Rust（`src-tauri/`）+ React 19 / TypeScript / Vite 7（`src/`）。

## 构建

需要 Rust（stable）、Node ≥ 20、WebView2（Windows 11 自带）。

```bash
npm install
npm run test        # 前端单元测试（vitest）
npm run test:rust   # Rust 单元测试（cargo test）
npm run build       # tsc --noEmit + vite build
npm run tauri build -- --bundles nsis   # 生成安装包与 exe
```

产物：`src-tauri/target/release/quicklaunch.exe`、`src-tauri/target/release/bundle/nsis/QuickLaunch_0.1.0_x64-setup.exe`。
运行前先 `npm run build`，否则 `dist/` 里是上一次的前端。

## 使用

- 默认热键 `Ctrl+Alt+Space`（被占用时自动降级到 `Ctrl+Alt+Shift+Space` 并在顶栏提示）。
- 直达热键：设置 →「快捷键」里可给剪贴板 / 便签 / 技能各录一个组合键，按下即直接打开对应视图；留空即关闭，默认全关。
- 启动页顶部有两行固定常用区（2×5 格）：只放 `Ctrl+P` 置顶的程序，按使用次数排，最多 10 个。启动页未输入时按 `Alt+1` 至 `Alt+9` 启动前九格，`Alt+0` 启动第十格；悬停格子右上角 `×` 可取消置顶。空位保留占位，首个空位点一下打开入口管理。未输入时列表不再重复显示这些置顶项；一旦输入查询则照常全量搜索。
- 视图靠输入调用，不用顶栏页签：直接输入 `剪贴板历史` / `快捷便签` / `Skills 速查` 回车即可进入对应视图（也可键入其关键词，如 `剪贴板`、`便签`、`技能`）；`Esc` 先回到启动视图，再按才隐藏窗口。
- 启动页默认只搜启动入口和启动相关命令，不混入便签、剪贴板历史或技能。搜索框前缀：`n ` 记便签（回车保存）、`c ` 跳到剪贴板搜索、`s ` 搜技能（回车进入技能页并定位到该项）、`qr ` 把后面的文字生成二维码、`f ` 用 Everything 查全盘文件（显式查询时会提示正在搜索、无结果、查询失败或缺少 `es.exe`）。
- 技能页按用途分组，可直接点「复制」或「打开」；「编辑分类」只维护 QuickLaunch 的本地分类文件，不修改原始 `SKILL.md`。顶栏图钉可让窗口在失焦时保持打开。
- 内联计算器：输入 `128*24`、`0xff`、`50%`、10/13 位时间戳即可，首行出结果，回车复制。
- 快捷链接：网址/程序入口的目标里写 `{query}`，输入「入口名或关键词 + 空格 + 内容」回车即带参打开。匹配最长的完整词组；例如同时配置 `gh` 和 `gh issue` 时，`gh issue 123` 把 `123` 传给后者。
- `Ctrl+K`（或空输入时 `→`）打开当前行的更多操作；列表内 `E` 编辑便签、`Space` 预览、`Ctrl+P` 置顶、`Del` 删除。

## 数据与日志

| 内容 | 常规模式 | 便携模式（`QL_PORTABLE=1`） |
| --- | --- | --- |
| 启动配置 `launcher.json` | `%APPDATA%\dev.local.quicklaunch\` | exe 同目录 |
| 配置历史备份 `config-backups\`（最近 5 份） | 与 `launcher.json` 同目录 | exe 同目录 |
| 应用设置 `app-settings.json`（文件夹打开方式、Everything 豁免） | `%LOCALAPPDATA%\dev.local.quicklaunch\` | exe 旁边的 `data\` |
| 技能分类 `skills-layout.json` | 与 `launcher.json` 同目录 | exe 同目录 |
| 剪贴板 `clipboard.json` + 图片 | `%LOCALAPPDATA%\dev.local.quicklaunch\` | exe 旁边的 `data\` |
| 便签 `notes.json` | 同上 | 同上 |
| 图标缓存 | `%LOCALAPPDATA%\dev.local.quicklaunch\icons\` | exe 旁边的 `data\icons\` |
| 扫描缓存 `discovered.json` | `%LOCALAPPDATA%\dev.local.quicklaunch\` | 同上 |
| 日志 `launcher.log` | `%APPDATA%\dev.local.quicklaunch\launcher.log` | exe 旁边的 `data\launcher.log` |
| 网页搜索兜底 `search-fallback.json` | `%LOCALAPPDATA%\dev.local.quicklaunch\` | 同上 |

便携模式下程序以 exe 所在文件夹为根目录；如果该文件夹不可写，会自动退回 `%APPDATA%`，并在设置「数据」页提示。

配置或数据文件损坏时不会被覆盖：会另存为 `*.broken-<时间戳>.json` 后从空白开始；设置里也可一键重置（先备份）。

## 已知限制

- 只面向 Windows 11；依赖 Win11 的圆角窗口与 WebView2。
- 剪贴板图片按位图（DIB）与 PNG 读取；资源管理器复制的文件按路径记录并写回 CF_HDROP，可粘贴回文件夹。
- 敏感内容启发式过滤（密码/密钥形态）默认开启，忽略程序列表默认含 KeePass、1Password。
- 自动启动写入 `HKCU\...\Run`；托盘右键可开关。
- 主题跟随 Windows 浅深色；窗口可能等到下一个 20 秒轮询才切换。
- 粘贴到以管理员权限运行的窗口会被 UIPI 拦截，只能「复制」后手动粘贴。
- 网页搜索兜底默认关闭；技能数据只读，扫描 `~/.agents/skills`、`~/.zcode/skills` 与其中的插件技能。

## 开发

- 安装版：`installMode: currentUser`，程序装到 `%LOCALAPPDATA%` 下的安装目录，无需管理员权限；卸载不清除用户数据。
- 目录：`src-tauri/src/`（`config` 配置、`launch` 启动与图标、`discover` 系统扫描、`shell` 窗口/托盘/热键、`clipboard` 剪贴板、`notes` 便签、`skills` 技能、`sys_cmd` 系统命令、`win`/`win_clip` Win32、`commands` IPC；前端 `src/lib/` 是搜索/计算器/快捷链接/命令聚合，`src/components/` 是各视图）。
- 调试：用 debug 构建时先 `npx vite --port 1420`（Tauri 在 debug 构建里把前端指向这个地址）；实测真实窗口可在启动进程时设置 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=<端口>` 后用 Chrome DevTools 协议查看 DOM/截图。`QL_DEBUG_DISCOVER=1` 输出扫描日志。
- 禁止在 `src-tauri/src` 与前端之间伪造 IPC 做验收，真机检查走 debug 构建的 CDP。
