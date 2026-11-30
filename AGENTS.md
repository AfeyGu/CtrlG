# CtrlG

CtrlG 在 Windows 托盘常驻，帮助「打开 / 另存为」对话框复用资源管理器目录。

接手先查当前进度、验收基线和下一步候选。功能状态、下一步或验收结论变化时同步更新进度页。 [PRD.md](PRD.md)

实现细节按任务查阅。 [整体设计](docs/DESIGN.md) · [对话框类型档案](docs/dialogs/_index.md) · [界面方案](docs/UI.md) · [新增目录来源](docs/cookbook/add-source.md)

## 常用命令

```powershell
cargo build --release                                    # 构建，产物 target\release\ctrlg.exe（双击常驻托盘）
cargo test --release                                     # 全部单测
cargo test --release shell_item                          # 只跑名字匹配的单测（如 shell_item / parse_known）
cargo run --example shelltest                            # Shell 窗口枚举诊断样例
powershell -NoProfile -ExecutionPolicy Bypass -File tools\verify.ps1          # 编译、单测、三模式及 Opus / Total Commander 验收
powershell -NoProfile -ExecutionPolicy Bypass -File tests\acceptance_test.ps1 -Mode save   # 单模式验收（open / savekf 同理）
```

改动后运行 `tools\verify.ps1`。本机工作区的历史问题与用例对照见 `.agents/notes/2026-11-27-mvp开发踩坑与裁决.md` §12。

## 大局架构

单线程 STA 消息模型，无任何工作线程：全部状态在 `src/main.rs` 的 `App`
（经 `AtomicPtr` 静态取回），WinEvent 前台/销毁钩子、低级键盘钩子、40ms 识别定时、
浮层 wndproc、托盘都在主线程消息循环里执行。跳转轮询的间隙用 `main::pump()` 继续抽消息，
期间 `App::busy` 防重入连点。

一次服务的数据流（跨文件主线）：

```
handle_foreground → pending(40ms 重试识别，子控件树异步就绪)
  → serve_dialog(能力探测：地址读不回即拒绝服务)
  → 合并各文件管理器目录、按路径去重 → popup::show（保留对话框当前目录）
  → 点击行 → dialog::jump
      ① 地址栏 UIA 读回比对（原句柄优先，失效重解析——打开型导航会重建控件树）
      ② 等对话框自身回填落定(≤600ms) → 恢复原文件名 → SetForegroundWindow 拉回对话框
  → 刷新列表，浮层常驻

重聚焦自动跳转：切回对话框时重新读取最近获焦的文件管理器窗口。
其活动目录有效且与对话框当前目录不同时，走 jump_and_refresh 自动跳转。
跳转期间用户切去其他进程时隐藏浮层，宿主 owner 的焦点抖动按 pid 排除。
```

`closed` 集合只记技术性不可服务（权限不足/能力不全/未识别）；Esc、切走前台只是隐藏，
重聚焦对话框重新取列表再弹。

写侧纪律：对目标对话框只发定向 `SendMessageTimeoutW`（`dialog.rs::send`），禁注入；
UIA 只读（`uia.rs`）；改 `dialog.rs::jump` 的消息序列/恢复时序前先读踩坑笔记。

## 平台事实（Win11 26100 实测，反直觉且已进回归用例）

- Shell 窗口项 QI 不到 `IWebBrowser2`（E_NOINTERFACE），取 `HWND/LocationURL` 须走 `IWebBrowserApp`。
- 对话框停在已知文件夹（如「文档」）时地址栏只显示本地化名，`parse_address` 经显示名反查补齐。
- 打开型对话框消费 IDOK 时销毁重建 Edit/工具栏句柄，轮询句柄必须容忍失效。
- 点浮层会把激活沿 owner 链转移走，跳转尾部必须 `SetForegroundWindow` 拉回对话框。
- DOpusRT `paths` 一次返回全部标签（含后台标签），`active_tab` 标记各栏当前可见的那条；双栏 `tab_state=1` = 源栏，单栏下 `tab_state` 是跨窗口的 source/destination/off 状态，不能用它挑栏：先看「该窗口可见标签是否唯一」，再才用 `tab_state=1` 区分双栏。
- Total Commander 通过窗口消息读取活动栏和当前目录，后台标签使用 `SAVETABS2`。锁定标签的导出路径可与当前地址不同，压缩包作为活动位置时导出会弹错误。 [Total Commander 接入](docs/total-commander.md)
- 本进程清单声明 UTF-8 活动代码页，`CP_ACP` 是 65001。解析外部程序写出的 ANSI 文本（如 TC 的 `.tab`）必须用系统默认 ANSI 代码页；`GetLocaleInfoW` 的返回串带结尾 NUL。
