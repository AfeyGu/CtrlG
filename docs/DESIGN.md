# CtrlG — 当前设计方案

> 状态：方案阶段 + **最小原型（MVP）已实现并通过自动化验收**（核心链路：识别 → 浮层 → 点击跳转 → 地址栏校验 → 恢复文件名；差距与已知缺口见 `README.md`）；本方案文档描述的是完整 v1，尚未全部实现
> 日期：2026-11-13（2026-11-12 压力测试稿的收敛版）；2026-11-27 对照 Pane 调研复测并修订触发段（详见 `docs/pane-notes.md`）
> 方法：联网查证（官方文档 / 项目 README / 官方论坛）＋ Windows 平台工程判断＋方案压力测试＋本机实测（UIA / Win32 消息）
> 目标：Windows 常驻小工具，在「打开 / 保存」文件对话框旁自动吸附一个目录列表浮层，点击某项即把对话框切到该目录；功能对标 Listary 的 Quick Switch
> 范围：**只做快捷切换**，不做文件搜索 / 索引 / 启动器（避免与 uTools 重叠）；Everything 调用属远期设想，本期不预留抽象
> 设计重点：通用能力层优先、失败可控、后台占用低
> 证据口径：`一手` = 官方文档或项目 README 原文；`实测` = 本机实际运行验证；`二手` = 论坛 / 媒体转述且未实测；`推断` = 由已核实事实反推、尚未验证

---

## 1. 项目定位

CtrlG 只做一件事：文件对话框出现时，在其下方自动吸附一个「当前打开的文件管理器目录」列表，用户点击某项即把该对话框切到这个目录。不做文件搜索、索引、启动器或规则订阅；不持久化历史目录（「最近用过」留二期）。

立项理由：现有 Quick Switch 实现在部分关键软件上不够完善，而用户已在用 uTools 作为启动器，不适合再装 Listary 这类全功能搜索工具；因此需要一个**只有快捷切换这一项功能**的常驻小工具。

设计上把三件事拆开：**取候选目录列表**（读侧）→ **用户点击选择**（交互）→ **把路径写进对话框**（写侧）。读写两侧各自分层降级，长尾适配以数据外置，不硬编码进核心。

> 命名备注：项目名为 CtrlG，但**不提供 `Ctrl+G` 快捷键**（交互全靠点击或自动触发）。命名沿用历史，不代表快捷键。

## 2. 问题定义

### 2.1 Quick Switch 是什么

Listary 官方把 Quick Switch 定义为 signature feature：「quickly jump to the target folder when saving or opening files」[1]。官方论坛里对 AHK 版 QuickSwitch 的描述是「does what Ctrl-G in Listary makes」[2]。中文文档另提到可在快速切换窗口里搜索文件夹、点击推荐（已打开的）文件夹跳转 [1]。

### 2.2 现有小工具为什么不够

社区实现以 AHK 为主。`gepruts/QuickSwitch` 是代表：GitHub Languages 显示 **AutoHotkey 100%**，256★ / v0.5，支持 File Explorer、Directory Opus、Total Commander、XYPlorer 四种文件管理器 [3]。但同一份 README 也暴露了局限：

- AutoSwitch 靠「计算窗口距离」这种启发式，还要用户手工录 `AutoSwitch exception`；
- Limitations 明写「无法读取以管理员权限运行的文件管理器信息」；
- To-Do 里仍挂着「A better user interface」。

另有 AHKv2 的 FolderMenuList 等同类实现 [11]。这类工具的共同问题是：界面简陋、对非标准对话框静默失效、适配靠脚本堆分支。即便是商业产品 Listary 7，其注入架构在浏览器打开/保存对话框上也因杀软拦截 hook DLL 而整体失效（[17] 的 2026-10 用户帖），说明这条技术路线的磨损是持续的。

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
| [8] | `IFileDialog::SetFolder`（`shobjidl_core.h`）存在；`IUIAutomationValuePattern::SetValue`「Sets the value of the element」，要求元素 `CurrentIsEnabled=TRUE` 且 `CurrentIsReadOnly=FALSE`。**本方案实测：目标对话框元素不支持该 Pattern，且不做进程内路线，`SetFolder` 不采用** | Microsoft Learn ＋ 本机实测 | 一手＋实测 |
| [9] | Listary V7 / 7.1 Beta 官方声明已用 **Rust 重写**（界面、应用逻辑、后台服务） | `listary.com/v7`、官方论坛 7.1 Beta 帖 | 一手 |
| [10] | Lertaro（原 SwiftList）：`.NET 10 (WPF)`；「自动挂载于 Windows 原生 Open/Save 对话框与 Explorer、Total Commander、Directory Opus、OneCommander」；「三进程架构……独立 Hook 进程 `Lertaro.Service --hook` 安全隔离」 | `github.com/Lertaro/Lertaro` 中文 README | 一手 |
| [11] | Flow Launcher 有「类似 Listary Ctrl+G 跳转」、Files 有 Listary 集成的 Quick switch、voidtools 论坛有 JumpToFolder / QuickSwitch、小众软件有 [AHKv2] FolderMenuList | 小众软件论坛、`files.community/listary-integration` 等 | 二手，未实测，未记录精确 URL |
| [12] | egui 官方定位为「immediate mode GUI library for Rust」，并明写「egui is **not a framework**」「doesn't know or care on what OS it is running」；`eframe` 用 `winit` + `egui-wgpu`（默认 wgpu）；Non-goals 含「Native looking interface」；README 自述接口仍在变动、会有破坏性更新 | `github.com/emilk/egui`（`README.md`）、`egui.rs` | 一手 |
| [13] | Tauri 在 Windows 用 **Microsoft Edge WebView2** 渲染（WRY + `tao`）；官网称二进制可小到 600 KB —— 这是**安装包体积**，不是后台内存占用 | `v2.tauri.app/start/prerequisites`、`v2.tauri.app`、`github.com/tauri-apps/tauri` | 一手 |
| [14] | ListView 官方定义：「显示一组项目的窗口……比简单 List Box 灵活得多」，可在图标 / 标签右侧的列里显示每项的附加信息；文档另有 Virtual List-View Style 专节 | `learn.microsoft.com/en-us/windows/win32/controls/list-view-controls-overview` | 一手 |
| [15] | `Inspect.exe`（随 Windows SDK 提供）可查看任意 UI 元素的 UIA 属性 / 控制模式与 MSAA 属性，树视图显示层级、数据视图显示全部暴露属性；UIA 树根为桌面 → 应用窗口 → 菜单 / 按钮 / 列表等，非固定结构、按需构建 | `learn.microsoft.com/en-us/windows/win32/winauto/inspect-objects`、`.../uiauto-treeoverview` | 一手 |
| [16] | 本机实测（Windows 11，WinForms `OpenFileDialog`，新式 `IFileDialog` 对话框；2026-11-27 复测修订触发结论）：对话框为 `#32770` → `DUIViewWndClassName` → `DUIListView`/`UIItemsView` 列表、`SysTreeView32` 导航窗格；文件名框 `ComboBoxEx32`(ID 1148) → `ComboBox` → `Edit`；地址栏 `ToolbarWindow32`(ID 1001) 的 UIA `Name` = `地址: <完整路径>`（可读）；`WM_SETTEXT` 写入文件名框成功且 `WM_GETTEXT` 读回一致；`ValuePattern` 在地址栏与文件名框上不支持；`InvokePattern` 在「打开」按钮上不支持；**写入目录路径后 `WM_COMMAND(IDOK,BN_CLICKED)` 与 `BM_CLICK` 均触发导航成功**——`GetDlgItem(对话框,IDOK)` 返回真实 `Button` 控件（DirectUI 外保留真按钮），lParam 用按钮句柄或 0 皆可、尾斜杠非必要；向 `Edit` 发 `WM_KEYDOWN(VK_RETURN)` 不触发；对话框前台时鼠标点击 + 回车可触发导航（地址栏变为目标目录）。以上均在前台条件下测得；非前台条件未测 | 本机实测（复测脚本 `%TEMP%\ctrlg-dlgtest\experiment.ps1`，记录见 `docs/pane-notes.md` §3） | 实测 |
| [17] | Listary 官方论坛：`ListaryHook32/64.dll`、`ListaryHookHelper32/64.exe` 长期存在（2014–2026）；Ctrl+G 失效与 hook helper 异常同现（2017 帖）；`ListaryHook32-6.0.4.0.dll_unloaded` 导致 devenv.exe 崩溃（2019 帖）；7.1 Beta（Rust 重写）仍在 Explorer / 文件对话框挂搜索栏（2026-10 官方公告）；7.x 在浏览器对话框失效被定位为杀软拦截 `ListaryHook64_7.1.0.1.dll`（2026-10 用户帖） | `discussion.listary.com` 若干帖子（topic 10325 等） | 一手平台，用户/官方帖 |
| [18] | Pane（LBEILC/Pane v1.0.0，GPL-3.0）的文件对话框跳转用纯外部消息实现，零注入：`SetWinEventHook` 前台事件 + 子控件签名识别；`IShellWindows` + Recent `.lnk` 取路径、激活序号近似 MRU；写侧 `WM_SETTEXT`（带尾斜杠）→ 补发 `CBN_EDITCHANGE` → `WM_COMMAND(IDOK)` → 轮询等待导航完成（文件名框文本变化 + 视图就绪，普通跳转**不比对地址栏目标**，落点校验由本项目 5.3 校验段承担）→ **恢复原文件名**；`Ctrl+G` 热键仅对话框活跃期注册；对话框类型用 comdlg32 本地化资源串比对 IDOK 文本判定；完整性级别高于自身即不服务。其消息序列已经本机复测成立 | `github.com/LBEILC/Pane` 源码（调研记录 `docs/pane-notes.md`）＋本机复测 | 一手＋实测 |

## 4. 关键判断

### 4.1 决定兼容性的是技术路径，不是语言

AHK 类脚本失效的根因（`推断`，由 [3] 的窗口距离启发式与提权限制反推）是识别判据粗糙（标题解析、窗口距离启发式、不验证子控件签名）与依赖模拟键入（焦点路径），而不是 AHK 语法能力不足，也不是 Win32 控件消息本身失效——后者已经 [16] 复测与 [18] 全线采用所证明：新式对话框（也是 `#32770`）上 `WM_SETTEXT` / `WM_COMMAND(IDOK)` 完全可用。换成 Rust 沿用同一套粗糙判据，一样失效；认真写的 AHK 通过 COM 调 UIA 也能改善。

「很多软件不支持」需要拆成两类：

| 类型 | 根因 | 换语言能否解决 |
| --- | --- | --- |
| (a) 脚本只认 `#32770`、解析窗口标题、未适配 Vista+ `IFileDialog`、受 UIPI 限制 | 实现偷懒 / 权限 | 能，但关键是换技术路径 |
| (b) 目标程序不创建系统文件对话框 | 没有系统对话框可改 | 不能，需逐软件适配或绕过 |

### 4.2 「自绘对话框」的范围界定

由 [4][5]，主流框架默认走**系统原生对话框**：Electron 的 `showOpenDialog` 是 native system dialog，Qt 静态函数默认 native；Flutter 桌面常用 `file_picker` 插件封装原生 `IFileDialog`，也不属自绘。因此真正需要逐软件适配的是少数显式选择：Qt 开了 `DontUseNativeDialog`、Java Swing `JFileChooser`、Adobe 系、部分国产软件自绘选择器，以及 IDE 内部的选择面板。

推论：用户感知的「很多软件不支持」，主因恐怕是 (a) 类而非自绘。**先把通用层做对，覆盖率即可上一个台阶**。Chromium 上传对话框有旁证支持走原生 `IFileDialog`（Listary 6.3 可在浏览器打开/保存对话框中挂工具栏，[17]），精确核实仍列入未决。

### 4.3 Rust 的真实价值

1. `windows-rs` 直接提供 UIA、Win32 消息、Shell COM 绑定，不必靠第三方脚本层猜控件；
2. 单文件、无运行时依赖、常驻占用低（[9] 的 Rust 重写即冲此点）；
3. 能做完整 GUI（egui / iced / slint / Tauri）——但**这一条与窗口兼容性无关**，不可当作理由。

进程内注入（`cdylib` + `IFileDialog::SetFolder`）曾是备选，现已排除：注入要全局铺基础设施（跨位数、AV 拦截、提权进程进不去、宿主崩溃连坐）；Listary 自身的现场记录显示这些风险真实存在（[17]），且 v1 的浮层在对话框外、无需注入即可完成跳转（[16]）。注入留作二期候选，需先有覆盖率数据支撑。

注意 [6]：crates.io 同名 `listary` 只是 CLI 搜索器，不能作为本项目基础。

### 4.4 硬边界（换语言也解不掉）

- **纯自绘且无 UIA 元素**：只能坐标点击 / 图像 / OCR；OCR 不做、坐标点击列二期，主题、语言、DPI、版本一变即失效；
- **UIPI 用户界面特权隔离**：低权限进程不能向高权限窗口发消息（平台限制，[3] 的 Limitations 亦印证）。`ChangeWindowMessageFilterEx` 是**接收方**（高权限窗口所属进程）调用的 API，外部工具无法替目标窗口开启，本项目用不上；跨 UIPI 的唯一现实路径是自身提权 / 服务化（发送方完整性级别 ≥ 目标）。v1 不默认提权，仅提供「以管理员身份重启」入口，System 级窗口不服务；
- **架构**：不做注入，自身程序提供 x64 / ARM64 构建即可（[2] 的 ARM bug 帖仅作旁证，不再是 DLL 位数问题）。

### 4.5 GKD 类比：架构同构，但三处地基不同

架构确实同构：通用引擎（无障碍服务读节点树）＋ 高级选择器（声明式定位）＋ 每应用一份规则（订阅）[7]。

更值得借鉴的是它解决了「N 个应用 × 版本 × 主题 × 语言」维护矩阵的三件事：**规则与引擎彻底分离**、**订阅把维护成本外移给社区**、**快照审查工具让写规则可离线调试**，而不是自己硬扛长尾。

本期采用：**规则与引擎分离**（默认规则内置，见 5.4）与**本地快照**；订阅、社区规则库、自动上传均不做。

三处不能照搬：

1. **控件树地基**：Android 无障碍是系统级统一 `AccessibilityNodeInfo` 节点树（Compose 也落语义树）；Windows 看起来是 Win32 控件 / MSAA / Chromium / Qt / Java 多套并存，但 **UIA 本身就是统一的归一层**（MSAA 经系统桥接、标准控件有系统提供者），外部工具只消费 UIA 一个 API，不必自建多后端归一化层。真正的空白只有完全不暴露 UIA 的纯自绘。
2. **动作性质**：GKD 是「看到文字 → 点一下」，无状态、幂等、失败代价低；本项目是**有状态事务**（取路径 → 写值 → 触发 → 等异步列表刷新 → 校验落点），且失败代价是**误操作**（存错目录、覆盖、点到取消）。规则语言需带等待、重试、校验、降级。
3. **标识稳定性**：Android 有包名 + Activity 稳定锚点；Windows 的窗口类名、进程名、标题都可能变，同一进程还能弹不同对话框。

产品层还有一条：GKD 点错最多没跳过广告，本项目点错可能把文件存到别处，因此不能静默点击。

## 5. 设计方案

> 口径补充：本节出现的部分 Windows 具体 API 与类名（`IShellWindows`、`#32770`、`SysListView32` / `LVS_OWNERDATA`、`IUIAutomationTreeWalker` 签名等）属平台通用做法，**未逐条核对官方文档**；已核实的为 UIA 树 / `Inspect.exe` [15]、ListView 控件 [14]，以及本机实测的读 / 写 / 触发路径 [16]。完整待核清单见「未决事项」第 7 条。

### 5.1 分层架构

```
L0 触发层   监听窗口事件 → 候选窗口 → 签名判据（类名 + 子控件签名，外置数据）→ 确认后弹出浮层并吸附
            生命周期：出生 / 跟随（移动、缩放、DPI）/ 失活与最小化时隐藏 / 对话框销毁时收掉
            对话框在前台时浮层保持显示，跳转后刷新列表。按 Esc 可收起，切回对话框时重显
             重聚焦自动跳转：切回对话框时，跳到最近获焦文件管理器的有效活动目录（首弹由用户点选）
            本期不提供全局快捷键；不做注入
L1 取路径层 多源平权枚举已打开文件管理器的目录 → 有序、去重列表（5.2）；空列表浮层照常显示空态行
L2 交互层   浮层列表（原生 ListView [14]），点击目录即跳转。按 Esc 或切换前台窗口时收起
L3 归一化层 对话框对象：触发时创建（识别 ＋ 读 / 写 / 触发三能力探测），点击后刷新；按外部可见能力分类，不按技术族
L4 执行层   规则引擎驱动（内置默认规则 / 用户外置规则 / 忽略清单，5.4），写入后读回校验（5.3）
L5 反馈层   成功 / 疑似成功（提交型）/ 降级 / 未识别 四类日志；托盘菜单手动保存快照
```

核心原则：**引擎不认识具体软件**——默认识别与操作本身即内置规则，长尾靠外置规则补（5.4）。L3 不是管线中「点击之后」的一步：识别与能力探测必须在弹浮层之前完成（否则无从决定弹不弹），点击后只做复核（防状态漂移）。「浮层出现」与「把路径写进对话框」是两步，但第一版浮层出现**依赖**对话框识别（范围切割见 5.6）。

### 5.2 取路径侧：当前打开目录的有序、去重列表

- **多源平权**：Explorer / Directory Opus / Total Commander / Arke / XYPlorer 等无高低之分，各自贡献当前打开的目录。
- **排序**：第一优先 = **最近一次获得焦点的文件管理器窗口的激活标签路径**；其余目录去重后罗列。DOpus 列出**全部标签页**，激活的那个打头；标签之间的先后无接口可查，按枚举顺序兜底。
- **MRU 判定**：采用「激活顺序近似」——常驻记录文件管理器窗口的焦点变化，触发时刻才枚举各源路径。不持久化历史、不常驻轮询路径变化。已知缺口：同一窗口内多个标签之间的先后无法精确区分，按标签顺序 / Z 序兜底。
- **空列表**：没有任何可用目录时浮层照常弹出，列表显示单行空态（点击无操作），日志记「无目录」；不持久化历史是 v1 的范围（「最近用过」留二期）。
- **不去重当前目录**（用户决策）：与对话框当前目录相同的项照常显示，点击为原地幂等跳转（零写入零副作用）。
- **已接入的源**包括 Explorer（`IShellWindows`）、Directory Opus（DOpusRT `paths`）、Total Commander（窗口消息读取两栏当前目录，`SAVETABS2` 补齐后台标签）和 Arke（集成 API 的 `WM_COPYDATA`，一次拿全部窗口、标签与窗格）。共用窗口激活顺序和路径去重，切回自动跳转取最近获焦窗口的活动目录。 [Total Commander 设置和查询边界](total-commander.md) · [Arke 接口](arke.md)
- **`IShellWindows` 降级为一个源**：它枚举注册到 Shell 的窗口（Explorer 系），不覆盖 DOpus 等自绘第三方管理器（枚举范围待核）。[3] 支持 DOpus 靠的是「窗口距离」启发式，正说明不能靠标准 Shell COM 枚举统一处理。
- 每源须提供独立适配；标题解析只作兜底（会随语言 / 布局 / 版本失效）。提权窗口读不到时明确降级并告知，不猜测。新增一个源的判定顺序、硬约束、改动清单与验收要求见 [新增目录来源](../cookbook/add-source.md)。

### 5.3 改对话框侧：按环节分工

**读、写、触发、校验四个环节各自选手段**，不做「跨技术族的整体降级」；能力探测在 L3 完成（5.1），所有路径由规则引擎驱动（5.4）。

| 环节 | v1 手段 | 依据 |
| --- | --- | --- |
| 读当前目录 | UIA 读地址栏 `ToolbarWindow32`(ID 1001) 的 `Name`（形如 `地址: C:\path`，需剥本地化前缀） | 实测 [16] |
| 写目标路径 | `WM_SETTEXT` 到文件名框 `Edit`（`ComboBoxEx32`(ID 1148) → `ComboBox` → `Edit` 嵌套链的末端 `Edit`），路径带尾斜杠（OpenFileDialog 上非必要，另存为场景防按文件名提交，待 spike 确认）；随后向父级补发 `WM_COMMAND(CBN_EDITCHANGE)`——`WM_SETTEXT` 不产生编辑通知，另存为可能残留 `SetFileName` 预填值 | 实测 [16][18] |
| 触发导航 | `WM_COMMAND(IDOK, BN_CLICKED)` 定向发送到对话框（lParam 按钮句柄或 0 皆可；`GetDlgItem(对话框,IDOK)` 返回真实 `Button`）；兜底：对话框前台时模拟 Enter | 实测 [16][18] |
| 校验落点 | 导航型：再读地址栏 `Name` 比对；提交型：窗口关闭即视为疑似成功 | 实测 [16] |

**明确不做**（实测证伪或成本过高）：

- 进程内注入 + `IFileDialog::SetFolder`：见 4.3；
- UIA `ValuePattern::SetValue` 写地址栏 / 文件名框：实测不支持（MSAA 桥只暴露 `Name` 等有限属性）；
- 向 `Edit` 直接发 `WM_KEYDOWN(VK_RETURN)`：实测不触发导航（对话框层面不消费该输入路径）；
- OCR、坐标点击：不做 / 二期。

**三条硬要求**：

- **写入后必须校验**：导航型读回比对；提交型（选文件夹对话框）以窗口关闭为疑似成功并向用户告知——既不许静默失败，也不许把提交型成功判成失败；
- **导航完成后恢复原文件名**：另存为场景文件名框被路径占用，跳转前记录原值、导航确认后写回；恢复失败视为本次跳转失败，显式告知（吸收自 [18]）；
- **能力不全时拒绝自动写入**：读不回 / 写不进 / 触发不了的对话框，直接走兜底，不硬试。

**校验三段式**：

1. **写前**：目标路径存在且是目录；
2. **写后**：轮询地址栏变化（超时约 2s）后比对完整路径（处理本地化前缀、短路径、大小写）；或对话框关闭 → 疑似成功（提交型）；
3. **失败**：降级并告知。

**兜底**：浮层显示路径 + 「复制」按钮，由用户自行粘贴；**不自动覆盖剪贴板**。

> 验收口径：兜底不计入成功案例；自动写入并校验通过（或提交型疑似成功）才算成功。

### 5.4 规则引擎与快照

- **规则引擎（v1 实现，最小集）**：引擎是解释器；**默认的通用识别与操作方式本身即内置规则**，开箱即用覆盖标准文件对话框；长尾用外置规则补；误报用忽略规则（`pass`）排除。思路对照 GKD 的「引擎 + 规则、规则与引擎分离」[7]，但默认规则内置（自用工具无审核问题）。
- **规则来源与优先级**：忽略规则 > 用户外置规则 > 内置默认规则（用户规则可覆盖默认）。三者共用同一套窗口特征（进程名 / 窗口类名 / 子控件签名，见 5.1 L0）。
- **规则动作（v1）**：`setValue` / `command`（发 `WM_COMMAND`，如 IDOK）/ `press`（模拟键入，兜底）/ `waitUntil` / `assert` / `fallback`，顺序执行，不做分支与循环；动作可带 `when` 前置条件（如 `dialog.alive`），用于导航型 / 提交型的收尾分流。
- **不做**：OCR；坐标点击（二期）；订阅、社区规则库、自动上传、远程分发；内置审查器。
- **快照**：**手动触发**，入口是托盘菜单「保存现场」；离线查看用外部工具（Inspect.exe，随 Windows SDK）或任意编辑器，**不提供内置查看器**（对照 `gkd-kit/inspect` [7] 的思路，但不自研）。
- **快照对象**：常驻维护一条「最近前台窗口」记录（排除自己的浮层 / 托盘），只存 `HWND + 时间戳 + 进程名 / 类名`，**不存内容**；触发时对该句柄抓 UIA 树 [15] + 截图 + 「命中哪条规则、哪一步失败、为什么降级、当时选的路径」，导出 `snapshot.json` + `snapshot.png`。句柄失效则明确提示，不抓错窗口凑数。
- **日志与快照分离**：轻量结构化日志自动记录成功 / 疑似成功 / 降级 / 未识别，以及**弹过浮层的窗口特征**（进程名 / 类名 / 签名摘要 / 是否权限不足）——供用户写忽略规则；不记路径与内容。重快照（含路径、文件名、窗口标题等敏感信息）才手动抓，导出须显式操作并脱敏。

规则格式：**v2 定案见 [adapters.md](adapters.md)**（本段下方的 JSON 是 v1 草案，字段以 adapters.md 为准）。

```json
{
  "match": { "process": "app.exe", "windowClass": "#32770", "signature": "modern|legacy|custom" },
  "steps": [
    { "action": "setValue", "target": "filenameEdit", "valueFrom": "currentFolder", "trailingSlash": true, "notifyEditChange": true },
    { "action": "command", "id": "IDOK" },
    { "action": "waitUntil", "condition": "addressBar.changed || dialog.closed", "timeoutMs": 2000 },
    { "action": "assert", "condition": "addressBar.path == currentFolder || (dialog.closed && dialog.submitType)" },
    { "action": "setValue", "target": "filenameEdit", "valueFrom": "original", "when": "dialog.alive" }
  ],
  "onFailure": "fallback:path+copy"
}
```

忽略规则（误报排除）同文件另一段：

```json
{
  "ignore": [
    { "match": { "process": "foo.exe", "windowClass": "#32770" }, "reason": "非文件对话框" }
  ]
}
```

### 5.5 技术栈（第一版定案）

| 项 | 决定 |
| --- | --- |
| 核心 | Rust + `windows-rs`（UIA / Win32 / Shell COM 绑定） |
| 浮层 | **原生 ListView** [14]，圆角面板与两行排版，最多露出 5 项，其余用滚轮逐行滚动，不显示滚动条。保持对话框焦点，置顶并跟随窗口。按 Esc 或切换前台窗口时收起。 [界面规格](UI.md#原生浮层) |
| 托盘 | 原生托盘图标 + 菜单（含「保存现场」「以管理员身份重启」） |
| 快照 | JSON + PNG 文件，外置查看 |
| 待评估 | `Ctrl+G` 快捷键、自动跳转开关、规则订阅、内置审查器、亚克力材质、OCR、坐标点击 |

**egui 移到「美化阶段再评估」**：第一版用原生控件是为先验证核心链路（自动吸附 → 点击跳转 → 能力探测写入），并避开 wgpu 上下文在「每次打开 / 保存都弹浮层」热路径上的冷启动风险 [12]。届时需实测首次弹出延迟与常驻占用，再决定是否引入 `eframe`。Tauri 已否决 [13]：为一个低频界面引入 WebView2 运行时与前端工具链不划算。B（C# / .NET 10 WPF [10]）保留为备选，不作本期路线。

选择依据始终是「能否低成本实现 5.3 的环节分工与 L3 归一化」，而非语言性能。

### 5.6 安全与失败处理

- **点击跳转**。初次识别对话框时显示目录列表，由用户点选。Esc 收起浮层。
- **切回时自动跳转**。同一对话框切离后再次获得前台时，重新读取最近获焦文件管理器窗口的活动目录。目标有效且与当前目录不同时跳转。跳转失败时显示列表和托盘气泡提示。
- **误操作代价高**：不做静默点击；任何写入后必须校验，失败即降级并显式告知；提交型成功也不得误判为失败。
- **识别不到目标对话框**：本期不弹浮层、不硬塞降级 UI；用户从托盘菜单手动抓快照，交给人补适配，日志记「未识别」。这是明确的**范围切割**，不是异常吞掉。
- **误识别**（非文件对话框被当成文件对话框）：由忽略规则兜底（5.4），不设暂停吸附开关——`#32770` 覆盖面过宽，签名判据必须保守，宁可漏不可错。
- **提权窗口**：v1 不服务。检测方式保守（`OpenProcess` 失败即视为不可访问）；不主动弹提示，日志记「权限不足」；托盘提供「以管理员身份重启」入口，由用户自行决定。
- 每步结果可观测（日志 + 快照）；「成功 / 疑似成功（提交型）/ 降级 / 未识别」均是一等状态。

## 6. 未决事项

1. **规则格式的最小字段定义**：`match` / `steps` / `ignore` 的字段冻结，以及 `snapshot.json` 的最小字段（快照要交给人读，字段不定就交不出去）
2. **识别判据与监听方式**：签名判据的提取（新式 / 旧式各一套）、窗口事件监听方式、位置跟随、DPI / 多屏；以及第一版后台占用的实测口径（浮层是每次打开 / 保存都弹的热路径）
3. **提权 / UIPI**：v1 不服务高权限窗口；是否在二期引入服务化（提权是唯一现实路径，`ChangeWindowMessageFilterEx` 不适用）
4. **支持范围**：Win10 / 11、x64 / ARM64、第一版文件管理器清单
5. **第一批验收 spike**：
   - 对话框签名提取与误报/漏报测试（含消息框、属性表等反例）
   - 读回 / 写入 / 触发各环节在**旧式对话框**（`GetOpenFileName`）上的可行性
   - 「选文件夹」对话框（`FOS_PICKFOLDERS`）写路径 + IDOK/回车的实际行为（导航 vs 提交并关闭）
   - **另存为（FileSaveDialog）**：无尾斜杠的目录输入是否被按文件名提交、`CBN_EDITCHANGE` 与恢复原文件名的必要性（[18] 的踩坑点）
   - 对话框三态（打开 / 另存为 / 选文件夹）判定手段：comdlg32 本地化资源串（369「保存」、439「选择文件夹」）比对 IDOK 文本（[18] 的做法）
   - `LegacyIAccessiblePattern` 能否写值 / 触发（UIA 的备选写入手段）
   - DOpus 取激活标签路径
   - 内置默认规则的识别率 / 成功率
   - 窗口行为（不抢焦点 / 置顶 / 吸附 / 失活隐藏）
   - egui 冷启动（美化阶段）
6. **egui 美化阶段评估**：列表呈现自由度（来源列、过滤框、分组配色）vs `eframe` + wgpu 依赖树与首次弹出延迟
7. **待核事实**：Chromium 上传对话框走原生 `IFileDialog` 的精确核实（已有 [17] 旁证）；`IShellWindows` 枚举范围；`SysListView32` / `WC_LISTVIEW` / `LVS_OWNERDATA` 具体常量名；`IUIAutomationTreeWalker` 签名；旧式 `#32770` 控件链与控件 ID；Inspect.exe vs Accessibility Insights 的工具选型（只影响调试工作流）
8. **远期**：Everything 搜索调用、`Ctrl+G` 快捷键、自动跳转设置、「最近用过」目录历史、坐标点击、进程内注入（需覆盖率数据支撑）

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
- [16] 本机实测记录（2026-11-13 首测、2026-11-27 触发段复测修订，Windows 11，WinForms `OpenFileDialog` 走新式 `IFileDialog`）——实测，非外部来源
- [17] `https://discussion.listary.com/t/10325` 及该论坛 ListaryHook / Ctrl+G 相关帖 — 官方论坛，一手平台（用户帖与官方公告）
- [18] `https://github.com/LBEILC/Pane`（v1.0.0 源码调研，Windows 11 常驻效率工具，GPL-3.0）＋ 本机复测 — 一手＋实测；详细拆解见 `docs/pane-notes.md`
