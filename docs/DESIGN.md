# CtrlG — 当前设计方案

> 状态：方案阶段，**未实现、未验证**；本版为一轮方案压力测试后的收敛稿
> 日期：2026-11-12
> 方法：联网查证（官方文档 / 项目 README）＋ Windows 平台工程判断＋方案压力测试；全程未做实机验证
> 目标：Windows 常驻小工具，在「打开 / 保存」文件对话框旁自动吸附一个目录列表浮层，点击某项即把对话框切到该目录；功能对标 Listary 的 Quick Switch（`Ctrl+G`）
> 范围：**只做快捷切换**，不做文件搜索 / 索引 / 启动器（避免与 uTools 重叠）；Everything 调用属远期设想，本期不预留抽象
> 设计重点：通用能力层优先、失败可控、后台占用低
> 证据口径：`一手` = 官方文档或项目 README 原文；`二手` = 论坛 / 媒体转述且未实测；`推断` = 由已核实事实反推、尚未验证

---

## 1. 项目定位

CtrlG 只做一件事：文件对话框出现时，在其下方自动吸附一个「最近打开目录」列表，用户点击某项即把该对话框切到这个目录。不做文件搜索、索引、启动器或规则订阅。

立项理由：现有 Quick Switch 实现在部分关键软件上不够完善，而用户已在用 uTools 作为启动器，不适合再装 Listary 这类全功能搜索工具；因此需要一个**只有快捷切换这一项功能**的常驻小工具。

设计上把三件事拆开：**取候选目录列表**（读侧）→ **用户点击选择**（交互）→ **把路径写进对话框**（写侧）。读写两侧各自分层降级，长尾适配以数据外置，不硬编码进核心。

> 命名备注：项目名为 CtrlG，但第一版**不实现 `Ctrl+G` 快捷键**（交互全靠点击）。命名与本期范围不一致，记录在此以免后续误导设计。

## 2. 问题定义

### 2.1 `Ctrl+G` 是什么

Listary 官方把 Quick Switch 定义为 signature feature：「quickly jump to the target folder when saving or opening files」[1]。官方论坛里对 AHK 版 QuickSwitch 的描述是「does what Ctrl-G in Listary makes」[2]。中文文档另提到可在快速切换窗口里搜索文件夹、点击推荐（已打开的）文件夹跳转 [1]。

### 2.2 现有小工具为什么不够

社区实现以 AHK 为主。`gepruts/QuickSwitch` 是代表：GitHub Languages 显示 **AutoHotkey 100%**，256★ / v0.5，支持 File Explorer、Directory Opus、Total Commander、XYPlorer 四种文件管理器 [3]。但同一份 README 也暴露了局限：

- AutoSwitch 靠「计算窗口距离」这种启发式，还要用户手工录 `AutoSwitch exception`；
- Limitations 明写「无法读取以管理员权限运行的文件管理器信息」；
- To-Do 里仍挂着「A better user interface」。

另有 AHKv2 的 FolderMenuList 等同类实现 [11]。这类工具的共同问题是：界面简陋、对非标准对话框静默失效、适配靠脚本堆分支。

**但要区分两件事**：别的软件在某个窗口上失效，可能是它自己的实现问题（只认 `#32770`、解析标题、未适配 `IFileDialog`、提权限制），**不等于该窗口技术上不可自动化**。本方案以此为戒：先做尽量通用的能力探测层，具体软件（如 AutoCAD 另存为）留到后面再说——该软件本机未安装，当前也无法实测。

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
| [12] | egui 官方定位为「immediate mode GUI library for Rust」，并明写「egui is **not a framework**」「doesn't know or care on what OS it is running」；`eframe` 用 `winit` + `egui-wgpu`（默认 wgpu）；Non-goals 含「Native looking interface」；README 自述接口仍在变动、会有破坏性更新 | `github.com/emilk/egui`（`README.md`）、`egui.rs` | 一手 |
| [13] | Tauri 在 Windows 用 **Microsoft Edge WebView2** 渲染（WRY + `tao`）；官网称二进制可小到 600 KB —— 这是**安装包体积**，不是后台内存占用 | `v2.tauri.app/start/prerequisites`、`v2.tauri.app`、`github.com/tauri-apps/tauri` | 一手 |
| [14] | ListView 官方定义：「显示一组项目的窗口……比简单 List Box 灵活得多」，可在图标 / 标签右侧的列里显示每项的附加信息；文档另有 Virtual List-View Style 专节 | `learn.microsoft.com/en-us/windows/win32/controls/list-view-controls-overview` | 一手 |
| [15] | `Inspect.exe`（随 Windows SDK 提供）可查看任意 UI 元素的 UIA 属性 / 控制模式与 MSAA 属性，树视图显示层级、数据视图显示全部暴露属性；UIA 树根为桌面 → 应用窗口 → 菜单 / 按钮 / 列表等，非固定结构、按需构建 | `learn.microsoft.com/en-us/windows/win32/winauto/inspect-objects`、`.../uiauto-treeoverview` | 一手 |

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

本期只采用其中两条：**规则外置**与**本地快照**；订阅、社区规则库、自动上传均不做（见 5.4）。

三处不能照搬：

1. **控件树地基**：Android 无障碍是系统级统一 `AccessibilityNodeInfo` 节点树（Compose 也落语义树）；Windows 是 Win32 控件 / MSAA / UIA / Chromium 无障碍树 / Qt 无障碍 / Java Access Bridge 碎片化，且可完全不暴露，需先做多后端归一化层。
2. **动作性质**：GKD 是「看到文字 → 点一下」，无状态、幂等、失败代价低；本项目是**有状态事务**（取路径 → 写值 → 回车 → 等异步列表刷新 → 校验落点），且失败代价是**误操作**（存错目录、覆盖、点到取消）。规则语言需带等待、重试、校验、降级。
3. **标识稳定性**：Android 有包名 + Activity 稳定锚点；Windows 的窗口类名、进程名、标题都可能变，同一进程还能弹不同对话框。

产品层还有一条：GKD 点错最多没跳过广告，本项目点错可能把文件存到别处，因此不能静默点击。

## 5. 设计方案

> 口径补充：本节出现的部分 Windows 具体 API 与类名（`IShellWindows`、`#32770`、`ChangeWindowMessageFilterEx`、`SysListView32` / `LVS_OWNERDATA`、`IUIAutomationTreeWalker` 签名等）属平台通用做法，**未逐条核对官方文档**；已核实的为 `IFileDialog::SetFolder`、`IUIAutomationValuePattern::SetValue` [8]，以及 UIA 树 / `Inspect.exe` [15]、ListView 控件 [14]。完整待核清单见「未决事项」第 7 条。

### 5.1 分层架构

```
L0 触发层   常驻监视「文件对话框出现」；识别到即自动弹出浮层并吸附在对话框下方
            跟踪移动 / 缩放 / DPI；本期不提供全局快捷键
L1 取路径层 多源平权枚举已打开文件管理器的目录 → 有序、去重列表（5.2）
L2 交互层   浮层列表（第一版：原生 ListView [14]）；点击某项才确定目标目录
L3 归一化层 把目标对话框抽象为统一对象：原生 IFileDialog / UIA 元素 / Win32 控件 / 未知
L4 执行层   按能力探测分派的降级链（5.3），写入后读回校验
L5 反馈层   成功 / 降级 / 未识别分类日志；托盘菜单手动保存快照
```

核心原则：**引擎不认识具体软件**，软件差异落在 L3 归一化与规则数据里；「浮层出现」与「把路径写进对话框」是两步，但第一版浮层出现**依赖**对话框识别（范围切割见 5.6）。

### 5.2 取路径侧：有序、去重的目录列表

- **多源平权**：Explorer / Directory Opus / Total Commander / XYPlorer 等无高低之分，各自贡献当前打开的目录。
- **排序**：第一优先 = **最近一次获得焦点的文件管理器窗口（及其激活标签）的当前路径**；其余目录去重后罗列。DOpus 取**激活的那个标签页**。
- **MRU 判定**：采用「激活顺序近似」——常驻记录文件管理器窗口的焦点变化，触发时刻才枚举各源路径。不持久化历史、不常驻轮询路径变化。已知缺口：同一窗口内多个标签之间的先后无法精确区分，按标签顺序 / Z 序兜底。
- **`IShellWindows` 降级为一个源**：它枚举注册到 Shell 的窗口（Explorer 系），不覆盖 DOpus 等自绘第三方管理器（枚举范围待核）。[3] 支持 DOpus 靠的是「窗口距离」启发式，正说明不能靠标准 Shell COM 枚举统一处理。
- 每源须提供独立适配；标题解析只作兜底（会随语言 / 布局 / 版本失效）。提权窗口读不到时明确降级并告知，不猜测。

### 5.3 改对话框侧：按能力探测分派的降级链

**按目标窗口实际暴露的能力选路线，不按软件名 / 技术族分类**（同一个软件的「打开」与「另存为」能力可能不同）：

1. **原生 `IFileDialog` 系**：进程内 Hook → `SetFolder` [8]
2. **UIA**：`IUIAutomationValuePattern::SetValue` 写地址栏 [8]（须元素可写、非只读）
3. **Win32 控件消息**：`#32770` + Edit / ComboBox + 回车
4. **模拟输入**：`SendKeys` 一类，受焦点 / 输入法 / 键盘布局 / 时序 / DPI 影响，**最脆**，只在以上皆不可用时尝试
5. **兜底**：复制路径到剪贴板 + 明确提示「此窗口不支持自动跳转，请手动粘贴」

两条硬要求：

- **写入后必须读回校验**（落点 == 目标目录），失败立即降级并告知，禁止静默失败；
- **能力探测全失败**时交给声明式规则补长尾（私有接口 / 坐标 / OCR），规则须带等待、重试、校验、降级的状态机语义 [7]。

> 验收口径：第 5 步只是**可用兜底，不计入成功案例**；只有自动写入并校验通过才算成功。

### 5.4 规则与快照（本期边界）

- **规则**：通用引擎 + 每应用一份声明式规则，**规则外置、默认不带规则** [7]；须带状态机语义（等待 / 重试 / 落点校验 / 失败降级）。**本期是否实现规则引擎未定**（见未决事项），格式示意仅作参考。
- **不做**：订阅、社区规则库、自动上传、远程分发；审查工具不写进主程序。
- **快照**：**手动触发**，入口是托盘菜单「保存现场」；离线查看用外部工具或任意编辑器，**不提供内置查看器**（可对照 `gkd-kit/inspect` [7] 的思路，但不自研）。
- **快照对象**：常驻维护一条「最近前台窗口」记录（排除自己的浮层 / 托盘），只存 `HWND + 时间戳 + 进程名 / 类名`，**不存内容**；触发时对该句柄抓 UIA 树 [15] + 截图 + 「走到第几层、为什么降级、当时选的路径」，导出 `snapshot.json` + `snapshot.png`。句柄失效则明确提示，不抓错窗口凑数。
- **日志与快照分离**：轻量结构化日志（第几层生效、成功 / 降级 / 未识别分类）仍自动记录，用于度量成功率；重快照（含路径、文件名、窗口标题等敏感信息）才手动抓，导出须显式操作并脱敏。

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

### 5.5 技术栈（第一版定案）

| 项 | 决定 |
| --- | --- |
| 核心 | Rust + `windows-rs`（Shell COM / UIA / Win32 绑定） |
| 浮层 | **原生 ListView** [14] + 无边框、不抢焦点、置顶、吸附跟随窗口 |
| 托盘 | 原生托盘图标 + 菜单（含「保存现场」） |
| 快照 | JSON + PNG 文件，外置查看 |
| 第一版**不做** | `Ctrl+G` 快捷键、自动跳转开关、规则订阅、内置审查器、界面美化 |

**egui 移到「美化阶段再评估」**：第一版用原生控件是为先验证核心链路（自动吸附 → 点击跳转 → 能力探测写入），并避开 wgpu 上下文在「每次打开 / 保存都弹浮层」热路径上的冷启动风险 [12]。届时需实测首次弹出延迟与常驻占用，再决定是否引入 `eframe`。Tauri 已否决 [13]：为一个低频界面引入 WebView2 运行时与前端工具链不划算。B（C# / .NET 10 WPF [10]）保留为备选，不作本期路线。

选择依据始终是「能否低成本实现 5.3 的降级链与 L3 归一化」，而非语言性能。

### 5.6 安全与失败处理

- **选中即执行即天然确认**：点击列表项才跳转；Esc / 点外面取消，零副作用。本期不做「自动跳到最近窗口」（避免绕开确认、且会在每次对话框出现时自动写入）。
- **误操作代价高**：不做静默点击；任何写入后必须校验，失败即降级并显式告知。
- **识别不到目标对话框**：本期不弹浮层、不硬塞降级 UI；用户从托盘菜单手动抓快照，交给人补适配，日志记「未识别」。这是明确的**范围切割**，不是异常吞掉。
- **提权窗口**需服务或提权 + 消息过滤，并明确标注不处理的场景（[3] 已证实读不到提权文件管理器）。
- 每步结果可观测（日志 + 快照）；「成功 / 降级 / 未识别」均是一等状态。

## 6. 未决事项

1. **规则引擎本期是否实现**，以及规则格式与 `snapshot.json` 的最小字段定义（快照要交给人读，字段不定就交不出去）
2. **自动吸附 / 常驻监视的实现边界**：窗口事件监听方式、位置跟随、DPI / 多屏；以及第一版后台占用的实测口径（浮层是每次打开 / 保存都弹的热路径）
3. **提权 / UIPI 边界**：是否引入服务或提权，及消息过滤的实际处理
4. **支持范围**：Win10 / 11、x64 / ARM64、第一版文件管理器清单
5. **第一批验收 spike**：DOpus 取激活标签路径、能力探测各层成功率、窗口行为（不抢焦点 / 置顶 / 吸附）、egui 冷启动（美化阶段）
6. **egui 美化阶段评估**：列表呈现自由度（来源列、过滤框、分组配色）vs `eframe` + wgpu 依赖树与首次弹出延迟
7. **待核事实**：Chromium 上传对话框是否走原生 `IFileDialog`；`IShellWindows` 枚举范围；`SysListView32` / `WC_LISTVIEW` / `LVS_OWNERDATA` 具体常量名；`IUIAutomationTreeWalker` 签名；`#32770` 控件链；`ChangeWindowMessageFilterEx`
8. **远期（不进本期、不预留抽象）**：Everything 搜索调用、界面美化、`Ctrl+G` 快捷键、自动跳转设置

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
- [12] `https://github.com/emilk/egui`（`README.md`，main 分支）、`https://www.egui.rs/` — 官方，一手
- [13] `https://v2.tauri.app/start/prerequisites/`、`https://v2.tauri.app/`、`https://github.com/tauri-apps/tauri`（README）— 官方，一手
- [14] `https://learn.microsoft.com/en-us/windows/win32/controls/list-view-controls-overview` — Microsoft Learn，一手
- [15] `https://learn.microsoft.com/en-us/windows/win32/winauto/inspect-objects`、`https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-treeoverview` — Microsoft Learn，一手
