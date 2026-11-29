# CtrlG

Windows 常驻小工具：文件「打开 / 另存为」对话框出现时，自动在对话框旁吸附一个目录浮层，
点击某项即把对话框切到该目录。功能对标 Listary 的 Quick Switch（`Ctrl+G`）。

**下载**：[最新 Release](https://github.com/AfeyGu/CtrlG/releases) —— 解压后双击 `ctrlg.exe` 即可运行，
`rules/` 目录是可编辑的适配规则（改完即生效，无需重启）。

支持 Windows 自带文件对话框、AutoCAD 经典对话框、WPS 自绘对话框；目录来源支持资源管理器、
Directory Opus、Total Commander。

设计全貌见 `docs/DESIGN.md`（v1 方案），适配规则格式见 `docs/adapters.md`。

点浮层里的目录即可跳转。列表显示目录名和路径，最多露出 5 项，其余用滚轮滚动查看，不显示滚动条。也可以在文件管理器里找到目标文件夹，再切回同一个对话框自动跳转。

开发进度与接手入口见 [PRD.md](PRD.md)。相关资料见 [整体设计](docs/DESIGN.md) · [对话框类型档案](docs/dialogs/_index.md) · [Pane 调研](docs/pane-notes.md) · [界面方案](docs/UI.md)。

## 构建 / 运行

```
cargo build                 # 产物 target\debug\ctrlg.exe
cargo run
```

- 双击 `target\release\ctrlg.exe` 即常驻托盘（Windows 子系统，无控制台窗口；托盘图标右键 → 退出）。
  日志：`%LOCALAPPDATA%\CtrlG\ctrlg.log`（开发时 `cargo run` 从终端启动，stderr 同步输出）。
- 前台事件触发浮层。跳转走 `WM_SETTEXT → CBN_EDITCHANGE → WM_COMMAND(IDOK)`，读回地址栏校验落点，再恢复用户输入的文件名。
- Windows 文件资源管理器、Directory Opus 和 Total Commander 的目录按窗口激活顺序合并去重。Total Commander 的后台标签需登记一次导出命令。目录为空时显示一行提示。 [Total Commander 设置](docs/total-commander.md#启用后台标签)
- 跳转后和点击对话框内部时，列表继续显示。切到其他窗口或按 Esc 时收起，切回时重显。列表收起后再按 Esc，由文件对话框处理。

## 验收

一键验证包含编译、单测、三种对话框模式和文件管理器专项验收。

```
powershell -NoProfile -ExecutionPolicy Bypass -File tools\verify.ps1
```

单测（含 CLSID 激活、Shell 项接口、已知文件夹反查）：`cargo test --release`。
三模式验收（逐个跑）：

```
cargo build
powershell -NoProfile -ExecutionPolicy Bypass -File tests\acceptance_test.ps1 -Mode save
powershell -NoProfile -ExecutionPolicy Bypass -File tests\acceptance_test.ps1 -Mode open
powershell -NoProfile -ExecutionPolicy Bypass -File tests\acceptance_test.ps1 -Mode savekf
```

脚本会自动：起 CtrlG → 开一个 Explorer 窗口 → 独立进程弹真实 WinForms 保存/打开对话框 →
模拟用户改文件名（报价.xlsx → 报价-终稿.xlsx）→ 真实鼠标点击浮层目标项 → 断言：
地址栏到达目标目录、对话框仍开着、用户文件名保留、宿主收到 `Cancel`（未被误提交）、
目标目录无新文件、CtrlG 日志记成功。测试期间屏幕上会短暂出现窗口，属预期。

三种模式：`-Mode save`（另存为主验收）、`-Mode open`（打开冒烟）、
`-Mode savekf`（另存为且对话框初始停在「文档」——已知文件夹地址栏只显示本地化名的回归用例）。

`tests/dialog_host.ps1` 是被驱动的对话框宿主；`examples/shelltest.rs` 是
`IShellWindows` 枚举的诊断样例（保留：记录了本机 Windows 26100 的平台事实，
见下）。

## MVP 相对 DESIGN.md v1 的差距

- 对话框覆盖：新式系统对话框、AutoCAD 经典对话框、WPS 自绘对话框已接入；选文件夹型不接管，
  旧式 `GetOpenFileName` 不识别（未做 spike）。
- 失败兜底 UI：只有托盘气泡通知，未实现「路径 + 复制」兜底面板。
- 忽略规则 / 快照：未实现；外置规则已实现（见 `docs/adapters.md`，规则文件放在 exe 同目录
  或 `%LOCALAPPDATA%\CtrlGules`，改完即生效）。
- 全局 `Ctrl+G` 快捷键列入后续评估。

## 已知缺口（记录到此，供收敛时处理）

1. ~~浮层 ListView 对辅助技术不可读~~ **已澄清为误判**（2026-11-29 复测）：本进程的
   comctl32 v6 正常应答 UIA，但**只在列表处于视觉激活态时**才建立辅助树。之前的探测
   发生在浮层已隐藏或无焦点时，因此拿到空条目。现在 `LVM` 子控件可被 UIA 读到
   `ListItem` 及其路径文本；自动化测试仍用「日志 + 窗口几何」是为了不依赖焦点状态。
2. **Windows 11 26100（24H2）的 Shell 窗口项不再暴露 `IWebBrowser2`**（QI 返回
   E_NOINTERFACE），取 `HWND/LocationURL` 需走基类 `IWebBrowserApp`。Pane 源码的
   取法（QI IWebBrowser2）在本机此版本上会失效——见 `examples/shelltest.rs`。

## 代码结构（对应 DESIGN.md 5.1 分层）

| 文件 | 层 | 职责 |
| --- | --- | --- |
| `src/main.rs` | L0/L5 | 前台事件触发、40ms 重试识别、托盘、消息循环、点击与自动跳转 |
| `src/sources.rs` | L1 | 枚举资源管理器目录、按窗口激活排序、合并重复路径 |
| `src/popup.rs` | L2 | 原生 ListView 浮层、位置跟随、Esc 收起 |
| `src/dialog.rs` | L3/L4 | 对话框签名识别（Pane 三规则）、写侧消息序列、地址栏校验、恢复文件名 |
| `src/uia.rs` | — | UIA 只读（地址栏工具栏 Name） |
| `src/log.rs` | L5 | 一行一条日志（原型阶段记录路径，收敛时脱敏） |
