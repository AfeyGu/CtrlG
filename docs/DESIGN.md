# CtrlG — 当前设计方案

> 状态：方案阶段，**未实现、未验证**
> 日期：2026-11-12
> 方法：联网查证（官方文档 / 项目 README）＋ Windows 平台工程判断；本轮未做实机验证
> 目标：Windows 常驻小工具，在「打开 / 保存」文件对话框里用快捷键把路径切到当前文件管理器打开的文件夹，功能对标 Listary 的 Quick Switch（`Ctrl+G`）
> 设计重点：**窗口覆盖率**与**失败可控**，不是文件搜索本身
> 证据口径：`一手` = 官方文档或项目 README 原文；`二手` = 论坛 / 媒体转述且未实测；`推断` = 由已核实事实反推、尚未验证

---

## 1. 项目定位

CtrlG 只做一件事：在任意文件对话框里，把目标文件夹快速切到「当前文件管理器正在浏览的目录」。设计上把「取当前路径」与「改对话框路径」拆成两个独立问题，各自分层降级；界面与规则外置，不把长尾适配硬编码进核心。

## 2. 问题定义

### 2.1 `Ctrl+G` 是什么

Listary 官方把 Quick Switch 定义为 signature feature：「quickly jump to the target folder when saving or opening files」[1]。官方论坛里对 AHK 版 QuickSwitch 的描述是「does what Ctrl-G in Listary makes」[2]。中文文档另提到可在快速切换窗口里搜索文件夹、点击推荐（已打开的）文件夹跳转 [1]。

### 2.2 现有小工具为什么不够

社区实现以 AHK 为主。`gepruts/QuickSwitch` 是代表：GitHub Languages 显示 **AutoHotkey 100%**，256★ / v0.5，支持 File Explorer、Directory Opus、Total Commander、XYPlorer 四种文件管理器 [3]。但同一份 README 也暴露了局限：

- AutoSwitch 靠「计算窗口距离」这种启发式，还要用户手工录 `AutoSwitch exception`；
- Limitations 明写「无法读取以管理员权限运行的文件管理器信息」；
- To-Do 里仍挂着「A better user interface」。

另有 AHKv2 的 FolderMenuList 等同类实现 [11]。这类工具的共同问题是：界面简陋、对非标准对话框静默失效、适配靠脚本堆分支。

## 3. 已核实事实

| 编号 | 事实 | 来源 | 口径 |
| --- | --- | --- | --- |
| [1] | Quick Switch 是 Listary 官方功能，作用是在打开/保存文件时跳到目标文件夹 | `help.listary.com/quick-switch` | 一手 |
| [2] | 官方论坛把 AHK QuickSwitch 描述为等价于 `Ctrl+G`；另有 ARM 下 Quick Switch 失效的 bug 帖 | `discussion.listary.com` | 一手平台，用户反馈未实测 |
| [3] | `gepruts/QuickSwitch` 为 AHK 100%，支持 4 种文件管理器，受提权窗口限制，界面改进未完成 | `github.com/gepruts/QuickSwitch` | 一手 |
| [4] | Electron `dialog` 模块开头即「Display **native system dialogs** for opening and saving files」 | `electronjs.org/docs/latest/api/dialog` | 一手 |
| [5] | Qt6 在 Windows / macOS 默认使用原生文件对话框；只有 `DontUseNativeDialog` 或 `AA_DontUseNativeDialogs` 才用 Qt 自绘 `QFileDialog` | `doc.qt.io/qt-6/qfiledialog.html` | 一手 |
| [6] | crates.io 上同名 Rust crate `listary` 是 CLI 模糊搜索 + 应用启动 + 索引缓存，**无对话框跳转**；README 还留着 `<your-repo-url>` 占位符 | `crates.io/crates/listary` | 一手 |
| [7] | GKD：基于无障碍 + 高级选择器 + 订阅规则的自定义屏幕点击应用；**默认不提供规则**，需本地规则或远程订阅；选择器类 CSS、能联系节点上下文；配 `gkd-kit/inspect` 做快照审查 | `github.com/gkd-kit/gkd`、`gkd.li` | 一手 |
| [8] | `IFileDialog::SetFolder`（`shobjidl_core.h`）存在；`IUIAutomationValuePattern::SetValue`「Sets the value of the element」，要求元素 `CurrentIsEnabled=TRUE` 且 `CurrentIsReadOnly=FALSE` | Microsoft Learn | 一手 |
| [9] | Listary V7 / 7.1 Beta 官方声明已用 **Rust 重写**（界面、应用逻辑、后台服务） | `listary.com/v7`、官方论坛 7.1 Beta 帖 | 一手 |
| [10] | Lertaro（原 SwiftList）：`.NET 10 (WPF)`；「自动挂载于 Windows 原生 Open/Save 对话框与 Explorer、Total Commander、Directory Opus、OneCommander」；「三进程架构……独立 Hook 进程 `Lertaro.Service --hook` 安全隔离」 | `github.com/Lertaro/Lertaro` 中文 README | 一手 |
| [11] | Flow Launcher 有「类似 Listary Ctrl+G 跳转」、Files 有 Listary 集成的 Quick switch、voidtools 论坛有 JumpToFolder / QuickSwitch、小众软件有 [AHKv2] FolderMenuList | 小众软件论坛、`files.community/listary-integration` 等 | 二手，未实测，未记录精确 URL |

## 4. 关键判断

### 4.1 决定兼容性的是技术路径，不是语言

AHK 类脚本失效的根因（`推断`，由 [3] 的窗口距离启发式与提权限制反推）是依赖传统 `#32770` 控件消息 / 模拟键入路径，而不是 AHK 语法能力不足。换成 Rust 沿用同一套机制，一样失效；认真写的 AHK 通过 COM 调 UIA 也能改善。

「很多软件不支持」需要拆成两类：

| 类型 | 根因 | 换语言能否解决 |
| --- | --- | --- |
| (a) 脚本只认 `#32770`、解析窗口标题、未适配 Vista+ `IFileDialog`、受 UIPI 限制 | 实现偷懒 / 权限 | 能，但关键是换技术路径 |
| (b) 目标程序不创建系统文件对话框 | 没有系统对话框可改 | 不能，需逐软件适配或绕过 |

### 4.2 「自绘对话框」的范围界定

由 [4][5]，主流框架默认走**系统原生对话框**：Electron 的 `showOpenDialog` 是 native system dialog，Qt 静态函数默认 native。因此真正需要逐软件适配的是少数显式选择：Qt 开了 `DontUseNativeDialog`、Java Swing `JFileChooser`、Flutter 桌面、Adobe 系、部分国产软件自绘选择器，以及 IDE 内部的选择面板。

推论：用户感知的「很多软件不支持」，主因恐怕是 (a) 类而非自绘。**先把通用层做对，覆盖率即可上一个台阶**。Chromium 上传对话框是否走原生 `IFileDialog`，本轮未单独核实，列入未决。

### 4.3 Rust 的真实价值

1. 能编 `cdylib` 做原生 Hook / 进程内注入，调 `IFileDialog::SetFolder` [8]——AHK 做这个需外挂 C++ DLL，非常别扭；
2. `windows-rs` 直接提供 Shell COM、UIA、Win32 绑定，不必靠 `SendKeys` 猜控件；
3. 单文件、无运行时依赖、常驻占用低（[9] 的 Rust 重写即冲此点）；
4. 能做完整 GUI（egui / iced / slint / Tauri）——但**这一条与窗口兼容性无关**，不可当作理由。

注意 [6]：crates.io 同名 `listary` 只是 CLI 搜索器，不能作为本项目基础。

### 4.4 硬边界（换语言也解不掉）

- **纯自绘且无 UIA 元素**：只能坐标点击 / 图像 / OCR，主题、语言、DPI、版本一变即失效；
- **UIPI 用户界面特权隔离**：低权限进程不能向高权限窗口发消息（平台限制，[3] 的 Limitations 亦印证），需提权或服务 + `ChangeWindowMessageFilterEx`；
- **架构**：x64 / ARM64 需分别适配（[2] 的 ARM bug 帖）。

### 4.5 GKD 类比：架构同构，但三处地基不同

架构确实同构：通用引擎（无障碍服务读节点树）＋ 高级选择器（声明式定位）＋ 每应用一份规则（订阅）[7]。

更值得借鉴的是它解决了「N 个应用 × 版本 × 主题 × 语言」维护矩阵的三件事：**规则与引擎彻底分离且默认不带规则**、**订阅把维护成本外移给社区**、**快照审查工具让写规则可离线调试**，而不是自己硬扛长尾。

三处不能照搬：

1. **控件树地基**：Android 无障碍是系统级统一 `AccessibilityNodeInfo` 节点树（Compose 也落语义树）；Windows 是 Win32 控件 / MSAA / UIA / Chromium 无障碍树 / Qt 无障碍 / Java Access Bridge 碎片化，且可完全不暴露，需先做多后端归一化层。
2. **动作性质**：GKD 是「看到文字 → 点一下」，无状态、幂等、失败代价低；本项目是**有状态事务**（取路径 → 写值 → 回车 → 等异步列表刷新 → 校验落点），且失败代价是**误操作**（存错目录、覆盖、点到取消）。规则语言需带等待、重试、校验、降级。
3. **标识稳定性**：Android 有包名 + Activity 稳定锚点；Windows 的窗口类名、进程名、标题都可能变，同一进程还能弹不同对话框。

产品层还有一条：GKD 点错最多没跳过广告，本项目点错可能把文件存到别处，因此不能静默点击。

## 5. 设计方案

> 口径补充：本节出现的 Windows 具体 API 与类名（`IShellWindows`、`#32770`、`ChangeWindowMessageFilterEx` 等）属平台通用做法，本轮**未逐条核对官方文档**；本节中已核实的仅有 `IFileDialog::SetFolder` 与 `IUIAutomationValuePattern::SetValue` [8]。详见「未决事项」第 11 条。

### 5.1 分层架构

```
L0 触发层   全局热键 + 文件对话框出现检测
L1 取路径层 Shell COM 枚举已开文件管理器窗口 → 当前文件夹（多源）
L2 归一化层 把当前对话框抽象为统一对象：原生 IFileDialog / UIA 元素 / Win32 控件 / 未知
L3 执行层   分层降级链（5.3）
L4 规则层   声明式规则 + 订阅 + 快照审查（借鉴 GKD）
L5 反馈层   不支持提示、操作确认、日志与快照
```

核心原则：**引擎不认识具体软件**，软件差异全部落在 L2 归一化与 L4 规则数据里。

### 5.2 取路径侧

用 Shell COM（`IShellWindows`）枚举 Shell 窗口取当前文件夹，**不解析窗口标题**。适配 Explorer / Directory Opus / Total Commander / OneCommander / XYPlorer 多源（[3][10] 已证明这些源可取）。提权窗口读不到时明确降级并告知，不猜测。

### 5.3 改对话框侧：分层降级链

按优先级依次尝试，失败即降级，全程可观测：

1. **原生 `IFileDialog` 系**：进程内 Hook → `SetFolder` [8]
2. **UIA**：`IUIAutomationValuePattern::SetValue` 写地址栏 [8]（须元素可写、非只读）
3. **Win32 控件消息**：`#32770` + Edit / ComboBox + 回车
4. **兜底**：复制路径到剪贴板 + 明确提示「此窗口不支持自动跳转，请手动粘贴」

**禁止静默失败**。第 4 步必须让用户看见，而不是假装成功。

### 5.4 规则系统

- 形态：通用引擎 + 每应用一份声明式规则；**规则外置，默认不带规则** [7]
- 分发：本地规则 + 远程订阅，规则与引擎版本解耦
- 调试：快照捕获 + 离线选择器测试（对应 `gkd-kit/inspect` [7]）
- 与 GKD 的差异：规则需带**状态机语义**（等待条件 / 重试 / 落点校验 / 失败降级），不能只有「选择器 + click」

规则格式示意（**未定案**）：

```json
{
  "match": { "process": "app.exe", "windowClass": "#32770" },
  "steps": [
    { "action": "setValue", "target": "uia:...", "valueFrom": "currentFolder" },
    { "action": "press", "key": "Enter" },
    { "action": "waitUntil", "condition": "uia:.../list.itemCount > 0", "timeoutMs": 1500 },
    { "action": "assert", "condition": "dialog.currentPath == currentFolder" }
  ],
  "onFailure": "fallback:clipboard+notify"
}
```

### 5.5 技术栈候选（未定案）

| 方案 | 优点 | 代价 |
| --- | --- | --- |
| A. Rust + `windows-rs` + `cdylib` Hook DLL + egui / iced / slint / Tauri | 单文件、低常驻、原生 COM 与注入直接 | GUI 自搭、Windows 绑定较新、UIPI 需自行处理 |
| B. C# / .NET 10 WPF（Lertaro 路线 [10]） | COM interop / UIA 一等公民、GUI 省事、已有可行先例 | 需 .NET 运行时、常驻占用较高 |
| C. 混合：Rust 核心 + Tauri WebView 前端 | 兼顾原生能力与界面效率 | 两层构建、体积增大 |

选择依据应是「能否低成本实现 5.3 的降级链与 L2 归一化」，而非语言性能。

### 5.6 安全与失败处理

- 误操作代价高：关键动作提供确认 / 撤销路径，不做静默点击
- 提权窗口需服务或提权 + 消息过滤，并明确标注不处理的场景
- 每步结果可观测（日志 + 快照），便于社区回报规则失效
- 规则的「不支持」是一等状态，不是异常吞掉

## 6. 未决事项

1. 自研 vs 直接使用 Lertaro / Flow Launcher / Listary V7
2. 最终技术栈（A / B / C）
3. 规则格式、订阅协议、快照工具是否自研
4. 是否需要服务 / 提权，及其安全边界
5. 支持范围：Win10 / 11、x64 / ARM64；文件管理器清单
6. 「确认」策略的具体形态（防误操作 vs 效率）
7. Chromium 上传对话框是否走原生 `IFileDialog`（待核）
8. Listary V7 中 Quick Switch 的免费 / Pro 归属（待核）
9. Lertaro 的 Hook 进程是否即用于对话框挂载（README 未明说两者关联，目前仅为推断 [10]）
10. Windows 多后端归一化层的具体接口（待设计）
11. Windows 侧具体 API / 类名的官方文档核对（`IShellWindows`、`#32770` 控件链、`ChangeWindowMessageFilterEx`）

## 7. 参考来源

- [1] `https://help.listary.com/quick-switch`、`https://help.listary.com/zh-Hans/quick-switch` — 官方文档，一手
- [2] `https://discussion.listary.com/` — 官方论坛相关帖（「Are there really no true listary alternatives?」「Quick Switch Doesn't Work with Arm」），一手平台，用户反馈未实测
- [3] `https://github.com/gepruts/QuickSwitch` — 项目 README 与 Languages，一手
- [4] `https://www.electronjs.org/docs/latest/api/dialog` — Electron 官方文档，一手
- [5] `https://doc.qt.io/qt-6/qfiledialog.html` — Qt6 官方文档，一手
- [6] `https://crates.io/crates/listary` — crate 页面，一手
- [7] `https://github.com/gkd-kit/gkd`、`https://gkd.li/guide/selector`、`https://gkd.li/guide/subscription`、`https://github.com/gkd-kit/inspect` — 官方仓库与文档，一手
- [8] `https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifiledialog-setfolder`、`https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationvaluepattern-setvalue` — Microsoft Learn，一手
- [9] `https://www.listary.com/v7`、Listary 官方论坛 7.1 Beta 帖 — 官方，一手
- [10] `https://github.com/Lertaro/Lertaro`（`Readmes/zh-CN.md`）— 项目 README，一手
- [11] 小众软件论坛（`meta.appinn.net`、`appinn.com`）、`files.community/listary-integration`、voidtools 论坛 — 二手转述，未实测，未记录精确 URL
