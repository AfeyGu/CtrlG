# Directory Opus 目录来源调研

### 执行摘要

CtrlG 可以通过 Opus 自带的 `dopusrt.exe /info` 获取实时目录。Windows 11 25H2 x64 和 Directory Opus 13.25.0.0 上，实测同窗口换标签、左右栏换焦点后都能读到新的源目录。首版建议让每个 Opus 文件窗口贡献一个当前目录，与 Explorer 一起按窗口最近获焦顺序排序。 [官方路径查询](https://docs.dopus.com/doku.php?id=reference:dopusrt_reference:retrieving_file_and_folder_information) · [CtrlG 取路径设计](DESIGN.md#52-取路径侧当前打开目录的有序去重列表)

### 逻辑框架与脉络

```text
文件管理器获焦 → 记录窗口激活顺序
对话框出现、切回或跳转后刷新 → 查询 Explorer 与 Opus → 按窗口确定当前目录
→ 校验路径 → 按激活顺序合并并去重 → 显示浮层或在切回时自动跳转
```

### 关键发现

- 本机一个双栏 Opus 窗口返回了 8 个标签。每栏选中的标签都有 `active_tab`，只有当前源栏的选中标签带 `tab_state="1"`。切到右栏、再在左栏换标签分别验证了这两个字段的作用。Opus 退到后台时仍可读到该窗口和源目录。试验结束后复核了原前台窗口、两栏选中标签、源栏及全部标签路径。 [Opus 字段说明](https://resource.dopus.com/t/parsing-the-content-of-filelist-txt/19162/7)
- Opus 返回的 `lister` 与 Win32 文件窗口句柄一致，本机窗口类为 `dopus.lister`。同窗口换标签时句柄保持一致。与 `Shell.Application.Windows()` 的枚举对照，8 个 Shell 窗口项中有 0 项属于 Opus。 [Microsoft Shell 窗口接口](https://learn.microsoft.com/en-us/windows/win32/api/exdisp/nn-exdisp-ishellwindows)
- 连续 20 次查询，从启动辅助进程到读出 XML，中位数 47.0 毫秒，P95 为 59.8 毫秒，最大 71.4 毫秒。这组数据来自已运行的 Opus 和 8 个标签，包含进程启动与 XML 读取，浮层端到端延时待测。 [Opus 官方论坛的接入说明](https://resource.dopus.com/t/does-opus-store-open-tab-paths-somewhere-autohotkey-script-optimization-question/54301/2)

### 详细分析

#### 查询与解析

可从已运行的 `dopus.exe` 定位同目录的 `dopusrt.exe`。本机也能通过 Windows 的 `App Paths\dopus.exe` 注册项查到安装位置。发起查询时核对 Opus 文件窗口和所属进程。 [DOpusRT 手册](https://docs.dopus.com/doku.php?id=reference:dopusrt_reference) · [Windows 进程路径接口](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-queryfullprocessimagenamew)

```text
"C:\Program Files\GPSoftware\Directory Opus\dopusrt.exe" /info "C:\Temp\CtrlG Opus\paths.xml",paths
```

`/info` 按自己的语法解析逗号。Rust 实测用 `CommandExt::raw_arg` 保留 `"<文件名>",paths` 的原样格式，输出路径含空格、逗号、中文时均可写出文件。把整个 `<文件名>,paths` 当作普通 `arg` 传入，本机同样得到退出码 0，但没有 XML。成功判据应包括本次独立临时文件、可解析的 XML 和 `<results command="paths" result="1">`。实测编码为带 BOM 的 UTF-8。路径取 `<path>` 节点正文，由 XML 解析器处理转义。 [Opus 命令格式](https://docs.dopus.com/doku.php?id=reference:dopusrt_reference:retrieving_file_and_folder_information) · [Rust `raw_arg`](https://doc.rust-lang.org/std/os/windows/process/trait.CommandExt.html#tymethod.raw_arg)

#### 活动目录与自动跳转

- 用 `lister` 把标签按窗口归组。双栏用 `tab_state="1"` 选源栏当前标签。`active_tab="1"` 和 `"2"` 分别标记左右栏或上下栏各自可见的标签。单栏候选方案是取唯一可见标签，仍需核对 destination 和 off 状态。`active_lister="1"` 表示 Opus 自身的活动窗口，跨应用排序使用 CtrlG 的窗口激活记录。 [源与目标栏](https://docs.dopus.com/doku.php?id=basic_concepts:source_and_destination) · [Opus 字段说明](https://resource.dopus.com/t/parsing-the-content-of-filelist-txt/19162/7) · [现有激活记录](../src/main.rs#L198)
- 先选活动标签，再验证它是否是文件对话框可以进入的实际目录。活动标签位于文件集合、FTP 或压缩包内部时，该窗口贡献零个目录。两个文件管理器提供同一路径时，按已有路径规范去重。用户点选或切回触发时，复用地址栏校验和文件名恢复。 [Opus 虚拟文件系统](https://docs.dopus.com/doku.php?id=basic_concepts:virtual_file_system) · [现有目录收集](../src/sources.rs#L23) · [跳转设计](DESIGN.md#53-改对话框侧按环节分工)
- 对话框触发时启动一次查询，用现有消息循环检查子进程完成并设置截止时间。核对对话框会话和前台状态后再应用结果，结束后清理临时文件。Opus 缺席、查询失败或超时时，Explorer 仍提供候选。最近操作的窗口是 Opus 且查询不到其有效目录时，本次切回走手动列表，避免跳到较早操作的目录。 [现有切回流程](../src/main.rs#L257) · [Opus 官方论坛的权限说明](https://resource.dopus.com/t/dopusrt-exe-with-admin-do-not-work-with-non-admin-dopus-exe/52743/2)

### 接入实现

- 代码位置 `src/opus.rs`：定位同目录 `dopusrt.exe`（由运行中的 `dopus.lister` 进程映像路径推导），用 `CommandExt::raw_arg` 传 `"<临时文件>",paths`，`CREATE_NO_WINDOW` 启动，不经控制台。查询由 `main.rs` 的 20ms 定时器轮询，最长 800ms；超时、非零退出、XML 不合法都会降级为只用资源管理器候选。
- 解析规则：根节点 `results[command=paths, result=1]`；**所有标签都进列表**（含当前没显示的后台标签），按 `lister` 归组后给每窗标注「激活标签」——双栏取 `tab_state="1"`（源栏）且带 `active_tab` 的那条，单栏只有一条可见标签就直接用它（不依赖 `side`，避开单栏下 `tab_state` 表示跨窗口复制状态的差异）。判不出唯一激活标签时窗口的候选照列、active 全为 false，自动跳转因此不触发，不拿另一栏或列表首项兜底。`lister` 须仍属于查询时的 Opus 进程，路径须是对话框可进入的实际目录（虚拟位置照样解析出来，由可用性过滤挡掉）。
- 合并与自动跳转：Opus 候选与资源管理器候选各自带窗口句柄，共用 CtrlG 的窗口激活顺序，稳定排序后按路径规范化去重。自动跳转目标单独取「最近获焦的窗口」对应的那一个目录，不拿列表首项兜底——Opus 窗口停在虚拟位置或查询失败时，不会误跳到较早操作的资源管理器目录。
- 失效：查询期间前台切到别的窗口即作废（带 WinEvent 事件时间的上界判断，避免「切走又立刻切回」时旧事件误杀新查询）；跳转后重新枚举，不缓存。
- 回归：`tests/opus_acceptance.ps1` 断言「Opus 当前目录进入列表且排在首位」「在 Opus 里换目录后切回自动跳到新位置」「跳转后对话框仍打开」，结束时把 Opus 源标签导航回原目录；Opus 未安装或未运行则跳过。`tools/verify.ps1` 在三个对话框模式之后调用它。

### 工程注意

- 每轮验收用独立新目录。Opus 发现自己所在的目录被删除会退回父目录，先删再建同名目录会让「Opus 当前在哪」与脚本预期不一致（实测表现为列表里出现父目录）。
- 引导前台：非交互运行时系统拒绝程序化抢前台，验收脚本先发一次假 Alt 松开（`keybd_event(0x12,0,2,0)`）再 `SetForegroundWindow`，并断言前台真的到手。

### 举一反三

窗口是否最近使用与窗口现在显示哪个目录是两类信息。CtrlG 用同一套窗口激活记录给两个来源排序，由各文件管理器提供自己的目录快照。同窗口内换标签时，序号可以保持原值，路径在触发时重读。 [CtrlG 取路径设计](DESIGN.md#52-取路径侧当前打开目录的有序去重列表)

### 共识领域

Opus 手册将 DOpusRT `/info` 作为供外部程序读取目录的接口，官方论坛也将临时 XML 写明为预期用法。当前方案所需的程序随 Opus 一起安装。 [DOpusRT 手册](https://docs.dopus.com/doku.php?id=reference:dopusrt_reference) · [Opus 官方论坛](https://resource.dopus.com/t/does-opus-store-open-tab-paths-somewhere-autohotkey-script-optimization-question/54301/2)

### 争议领域

全量标签也可以作为手选目录。首版沿用设计的活动目录范围，每个窗口贡献一项，优先验证切回时的落点。标签是否扩展到手选列表需要单独决定。 [CtrlG 取路径设计](DESIGN.md#52-取路径侧当前打开目录的有序去重列表)

### 空白与进一步研究

- 待验：单栏窗口、多个 Opus 窗口与资源管理器并存时的排序；两款管理器交替获焦、重复路径、当前标签为虚拟位置、不同权限与 Opus 关闭时的回退。
- 待定时：浮层端到端延时（当前只测到查询本身 P95 约 60ms）。
- 已验：全部标签进列表、激活标签打头的解析规则（单测）；本机实测浮层 `[弹出] 7 项`（Opus 8 个标签按路径去重后 7 条），首项为该窗口激活标签，换目录后切回自动跳转，跳转后对话框仍打开。 [Opus 验收脚本](../tests/opus_acceptance.ps1) · [通用验收脚本](../tests/acceptance_test.ps1)

### 参考来源

- Directory Opus 官方手册，外部查询命令和虚拟位置范围。 [文件与目录信息](https://docs.dopus.com/doku.php?id=reference:dopusrt_reference:retrieving_file_and_folder_information) · [虚拟文件系统](https://docs.dopus.com/doku.php?id=basic_concepts:virtual_file_system)
- Directory Opus 官方论坛，维护者解释 XML 字段语义和访问权限。 [XML 字段](https://resource.dopus.com/t/parsing-the-content-of-filelist-txt/19162/7) · [权限](https://resource.dopus.com/t/dopusrt-exe-with-admin-do-not-work-with-non-admin-dopus-exe/52743/2)
- Rust 标准库文档，Windows 命令行参数传递。 [CommandExt](https://doc.rust-lang.org/std/os/windows/process/trait.CommandExt.html#tymethod.raw_arg)
