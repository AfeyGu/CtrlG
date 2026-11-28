# Pane 文件跳转调研（CtrlG 对照）

> 目的：Pane（`github.com/LBEILC/Pane`，GPL-3.0，.NET 10 WinUI 3 + C++ 原生层）实现了与 CtrlG 同类的「文件对话框跳转」，本文拆解其原理、记录本机复测，并给出对 DESIGN.md 的吸收清单。
> 口径：`一手` = Pane 源码（clone 于 2026-11-27，v1.0.0）；`实测` = 本机复现验证；`推断` = 由源码反推未验证。
> 许可警示：Pane 为 **GPL-3.0**。借鉴思路、消息序列、判据设计不受限；**不得复制其代码**（含改写式移植）。

## 1. 技术路线总览

Pane 与 CtrlG v1 同走**纯外部消息路线**：零注入、零 UIA 写入。分层对应：

| CtrlG 层 | Pane 对应 | 位置 |
| --- | --- | --- |
| L0 触发 | `SetWinEventHook(EVENT_SYSTEM_FOREGROUND / EVENT_OBJECT_DESTROY)`，`WINEVENT_OUTOFCONTEXT` | `src/Pane.Native/FolderJump.cpp:225` |
| L3 归一化 | `#32770` + 子控件签名（`SHELLDLL_DefView` + 可见 IDOK + 文件名框三规则），歧义不接管 | `src/Pane.Native/FolderJumpPolicy.h:9` |
| L1 取路径 | `IShellWindows` 枚举 + Recent `.lnk`；激活序号近似 MRU | `FolderJump.cpp`（`Entries()`） |
| L4 执行 | `WM_SETTEXT` → `CBN_EDITCHANGE` → `WM_COMMAND(IDOK)` → 轮询校验 → 恢复原文件名 | `FolderJump.cpp:67`（`Jump`） |
| L2 浮层 | WinUI 3 `GlassPanel`，`DWMWA_EXTENDED_FRAME_BOUNDS` 定位，不激活显示 | `src/Pane.App/App.DialogBar.cs` |

## 2. 各层实现细节

### 2.1 触发与识别

- 前台变化驱动，**不轮询**：`EVENT_SYSTEM_FOREGROUND` 回调里判 `#32770`，起 40ms 定时器（上限 2s）等子控件树就绪——对话框内容异步构建，立判会漏。
- 签名判据（`FolderJumpPolicy.h`）：可见 `SHELLDLL_DefView` + 可见 `Button(IDOK)` 才算文件对话框；文件名框三规则按优先级：`Edit` id=0x480 → 父 `ComboBox` id=0x47c → `FloatNotifySink` 下唯一 `Edit(1001)` 候选。**歧义返回空，不接管**。
- 权限边界：`OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` + `TokenIntegrityLevel` 比较，目标完整性级别高于自身即不服务——与 DESIGN.md 4.4 一致。

### 2.2 热键（Ctrl+G 的按需注册）

`RegisterHotKey` 注册在专用线程，**仅在识别到对话框为前台时注册，对话框销毁/失焦立即注销**（`FolderJump.cpp:162` `Register()`）。全程不与其他软件的 Ctrl+G 冲突。DESIGN.md 本期不做快捷键，但该模式证明：快捷键常驻冲突问题存在工程解。

### 2.3 取路径侧

- `IShellWindows` → `IWebBrowser2.get_LocationURL` → `PathCreateFromUrlW`；只收 `CabinetWClass/ExploreWClass`。
- MRU：`EVENT_SYSTEM_FOREGROUND` 维护 `activated` 序号表（`FolderJump.cpp:192`）——与 DESIGN.md 5.2 的「激活顺序近似」同构。
- Recent 源：`%APPDATA%\Recent` 的 `.lnk` 经 `IShellLink::GetPath` 直读（不 Resolve，不弹失效提示），上限 8 条。
- 过滤：只收绝对路径（`X:\` 或 UNC 开头）+ `PathIsDirectoryW`（虚拟位置排除）；去重键 = 小写 + `/`→`\` + 去尾斜杠。
- **仅覆盖 Explorer**，不服务 DOpus/TC 等第三方管理器——CtrlG 5.2 的多源平权是其超集。

### 2.4 写侧消息序列（`Jump`，核心参考）

```
WM_GETTEXT          → 读原始文件名（跳转后要还原）
WM_SETTEXT          → 写目标目录，带尾斜杠（强制按目录解析，防按文件名提交）
WM_COMMAND(CBN_EDITCHANGE) → 父 ComboBox   ← WM_SETTEXT 不产生编辑通知；另存为会残留 SetFileName 预填值
WM_COMMAND(IDOK, BN_CLICKED, lParam=按钮句柄) → 对话框 → 目录路径被解析为导航
轮询 ≤2s            → WM_GETTEXT 变化且视图就绪 = 对话框已消费输入
                      （普通跳转只确认「文本变了」，不比对地址栏目标路径；落点校验是 CtrlG 5.3 校验段自己承担的）
WM_SETTEXT          → 恢复原始文件名（另存为场景，路径不得留在文件名框）
```

- 全程 `SendMessageTimeoutW`（`SMTO_ABORTIFHUNG|SMTO_BLOCK`，1.5s 超时）定向发送；不碰剪贴板、不模拟全局键盘。
- 自动跳转（对话框一开即跳）带竞态保护：记录初始文件名，跳转前比对（用户已打字则放弃）+ 前台校验 + 活体校验。
- UIPI 之外无兜底 UI：能力不足直接静默放弃（`try{...}catch{}`），失败仅诊断日志——比 CtrlG 5.6 的「降级并告知」更简。

### 2.5 浮条跟随

- 识别后对目标 PID+线程挂 `EVENT_OBJECT_LOCATIONCHANGE / MINIMIZE / STATECHANGE` 三个钩子（精准过滤，不全局），16ms 防抖后回调位置（`DWMWA_EXTENDED_FRAME_BOUNDS`，DPI 准确）与状态位。
- 对话框类型判定用 **comdlg32.dll 自带本地化资源串**（369=「保存」、439=「选择文件夹」）比对 IDOK 文本（`DialogTracker.h:28`）——不硬编码文案，随系统语言自适应。
- 文件类型筛选走 250ms 轮询 ComboBox（组合框不保证发 WinEvent 的补偿手段）。

## 3. 本机复测（2026-11-27，DESIGN.md [16] 触发结论裁决）

环境：Windows 11，WinForms `OpenFileDialog`（新式 `IFileDialog`，`#32770`，标题 `CtrlG-TEST`）。脚本：`%TEMP%\ctrlg-dlgtest\experiment.ps1`（对话框前台保持）。

| 用例 | 写入 | 触发 | 结果 |
| --- | --- | --- | --- |
| E1 | `C:\Windows\` | `WM_COMMAND(IDOK,BN_CLICKED,lParam=按钮句柄)` | **导航成功** |
| E4 | `C:\Program Files\` | 同上，lParam=0 | **导航成功** |
| E1b | `C:\Users\Public\` | `SETTEXT`+`CBN_EDITCHANGE`+IDOK | **导航成功** |
| E3 | `C:\ProgramData\` | `BM_CLICK` → IDOK 按钮 | **导航成功** |
| E5 | `C:\Users\<用户名>\` | `WM_KEYDOWN/UP(VK_RETURN)` → Edit | **不触发** |
| E2 | `C:\Users`（无尾斜杠） | 同 E1 | **导航成功** |

关键事实：

1. **DESIGN.md 原实测「`BM_CLICK`/`WM_COMMAND(IDOK)` 均不触发导航」被推翻**。`GetDlgItem(对话框, IDOK)` 返回**真实 Win32 Button**（实测 class=`Button`、text=`打开(&O)`），新式对话框在 DirectUI 外保留了真按钮；`BM_CLICK` 与 `WM_COMMAND(IDOK)` 均有效。
2. 向 `Edit` 直接发 `WM_KEYDOWN(VK_RETURN)` 不触发导航——原结论中唯一成立的一条；Pane 也不依赖此路径。
3. lParam 构造（按钮句柄 vs 0）、尾斜杠、`CBN_EDITCHANGE` 对 OpenFileDialog 的导航触发均**非必要条件**。
4. 前提：对话框处于前台（与 CtrlG/Pane 的实际服务路径一致）。实验未逐例断言前台句柄，依据是模态对话框默认获焦且全程无用户操作。非前台条件未测——外部进程从模态对话框抢前台受系统前台锁定限制，且两产品的服务路径均在前台，暂不构成 v1 设计变量（后台补测脚本 `fgtest.ps1` 因抢前台失败而中止，结论记「未测」）。
5. **另存为（FileSaveDialog）场景未测**：无尾斜杠的目录输入是否被按文件名提交、文件名恢复与 `CBN_EDITCHANGE` 的必要性，留待 spike。

## 4. 吸收清单（对应 DESIGN.md 变更）

| 来源细节 | 吸收到 DESIGN.md | 理由 |
| --- | --- | --- |
| `WM_COMMAND(IDOK)` 触发导航 | 5.3 触发行更新为定向消息方案 | 实测裁决：比模拟 Enter（需前台+物理输入路径）更可控 |
| 恢复原始文件名 | 5.3 两条硬要求补充 | 另存为跳转后文件名框被路径污染，原设计缺口 |
| `CBN_EDITCHANGE` 补通知 | 5.3 补充 | 另存为缓存 `SetFileName` 预填值 |
| 尾斜杠 | 5.3 写入值规范 | OpenFileDialog 非必要，另存为防误提交（待 spike 确认） |
| comdlg32 资源串判对话框类型 | 未决事项候选 | 打开/另存为/选文件夹三态判定，随系统语言自适应 |
| 热键按需注册 | 未决事项候选（本期不做快捷键） | 证明热键冲突存在工程解，二期引入 Ctrl+G 时用 |
| 完整性级别检查、签名歧义不接管 | 与现有设计一致，无需改动 | 相互印证 |

## 5. 未吸收 / 待验证

- Pane 取路径仅 Explorer 源：CtrlG 仍按 5.2 多源平权（DOpus/TC 独立适配）。
- Pane 失败静默放弃、无兜底 UI：CtrlG 保持 5.6「降级并告知 + 复制兜底」，不改。
- Pane 的浮条是搜索框（Everything 驱动）：CtrlG 的浮层是目录列表 + 假设不做搜索，交互形态不同，仅跟随定位机制可参考。
- 待测：另存为场景消息行为（见 DESIGN.md 未决事项 5）；旧式 `GetOpenFileName` 对话框上本套消息是否同样有效。
