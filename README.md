# CtrlG

Windows 常驻小工具：文件「打开 / 另存为」对话框出现时，自动在对话框下方吸附一个
「当前资源管理器打开的目录」浮层，点击某项即把对话框切到该目录。
设计全貌见 `docs/DESIGN.md`（v1 方案），本仓库当前是**最小原型（MVP）**。

日常用法两种：点浮层里的目录直接跳；或切到资源管理器找到目标文件夹，**切回对话框自动跳过去**（无需再点）。

文档地图：方案 `docs/DESIGN.md` · 对话框类型档案 `docs/dialogs/_index.md` ·
Pane 调研 `docs/pane-notes.md` · 美化阶段目标 `docs/UI.md`。

## 构建 / 运行

```
cargo build                 # 产物 target\debug\ctrlg.exe
cargo run
```

- 双击 `target\release\ctrlg.exe` 即常驻托盘（Windows 子系统，无控制台窗口；托盘图标右键 → 退出）。
  日志：`%LOCALAPPDATA%\CtrlG\ctrlg.log`（开发时 `cargo run` 从终端启动，stderr 同步输出）。
- 零注入、零轮询：前台事件驱动；写入走 `WM_SETTEXT → CBN_EDITCHANGE → WM_COMMAND(IDOK)`，
  落点以地址栏 UIA 读回比对为准，跳转后恢复用户原文件名。
- 目录来源（MVP）：仅 Explorer（`IShellWindows`），按前台激活序近似 MRU，排除对话框当前目录。

## 验收

一键全跑（编译 + 单测 + 三模式验收，改动后必跑）：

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

- 单对话框类型收窄：只服务新式文件对话框（打开 / 另存为，导航型）；选文件夹型不接管
  （签名自然排除），旧式 `GetOpenFileName` 不识别（未做 spike）。
- 失败兜底 UI：只有托盘气泡通知，未实现「路径 + 复制」兜底面板。
- 忽略规则 / 外置规则 / 快照：未实现，行为全部内置。
- Esc 取消、点外面取消已实现并经注入输入验证：Esc#1 被低级键盘钩子吞掉、只收浮层（对话框无恙），
  Esc#2 才到达对话框将其关闭；点外面收起浮层。曾有一个 bug：`install_hooks` 重复安装钩子导致
  键盘钩子失效，已修复（每种钩子单次安装/隐藏时逐一卸载）。
- 无 `Ctrl+G` 快捷键（设计 v1 本就不做，交互全靠点击）。

## 已知缺口（记录到此，供收敛时处理）

1. **浮层 ListView 对辅助技术不可读**：本进程加载的 comctl32 v6 未应答
   `WM_GETOBJECT`（UIA/MSAA 都拿不到条目；对照：.NET 宿主进程的控件正常）。
   嵌入 comctl6 依赖清单、显式加载 oleacc.dll 均未解决，根因未明。
   影响：屏幕阅读器读不到列表；自动化测试改用「日志 + 窗口几何坐标」点击。
2. **Windows 11 26100（24H2）的 Shell 窗口项不再暴露 `IWebBrowser2`**（QI 返回
   E_NOINTERFACE），取 `HWND/LocationURL` 需走基类 `IWebBrowserApp`。Pane 源码的
   取法（QI IWebBrowser2）在本机此版本上会失效——见 `examples/shelltest.rs`。

## 代码结构（对应 DESIGN.md 5.1 分层）

| 文件 | 层 | 职责 |
| --- | --- | --- |
| `src/main.rs` | L0/L5 | 前台事件触发、40ms 重试识别、托盘、消息循环、点击跳转编排 |
| `src/sources.rs` | L1 | IShellWindows 枚举 + MRU + 去重 + 排除当前目录 |
| `src/popup.rs` | L2 | 原生 ListView 浮层、位置跟随、Esc / 点外面取消（低级钩子） |
| `src/dialog.rs` | L3/L4 | 对话框签名识别（Pane 三规则）、写侧消息序列、地址栏校验、恢复文件名 |
| `src/uia.rs` | — | UIA 只读（地址栏工具栏 Name） |
| `src/log.rs` | L5 | 一行一条日志（原型阶段记录路径，收敛时脱敏） |
