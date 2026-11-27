# CtrlG

Windows 常驻托盘工具：文件「打开/另存为」对话框出现 → 吸附「当前打开的目录」浮层 → 点击跳转。
方案全貌 `docs/DESIGN.md`（L0–L5 分层，行为争议以它为准）；对话框类型档案 `docs/dialogs/_index.md`；
美化阶段目标 `docs/UI.md`（未实现）。

## 常用命令

```powershell
cargo build --release                                    # 构建，产物 target\release\ctrlg.exe（双击常驻托盘）
cargo test --release                                     # 全部单测
cargo test --release shell_item                          # 只跑名字匹配的单测（如 shell_item / parse_known）
cargo run --example shelltest                            # Shell 窗口枚举诊断样例
powershell -NoProfile -ExecutionPolicy Bypass -File tools\verify.ps1          # 一键：编译+单测+三模式验收，全绿才 exit 0
powershell -NoProfile -ExecutionPolicy Bypass -File tests\acceptance_test.ps1 -Mode save   # 单模式验收（open / savekf 同理）
```

改动后必跑 `tools\verify.ps1`——历史踩坑全部固化为回归断言
（对照表见 `.agents/notes/2026-11-27-mvp开发踩坑与裁决.md` §12）。

## 大局架构

单线程 STA 消息模型，无任何工作线程：全部状态在 `src/main.rs` 的 `App`
（经 `AtomicPtr` 静态取回），WinEvent 前台/销毁钩子、低级键盘钩子、40ms 识别定时、
浮层 wndproc、托盘都在主线程消息循环里执行。跳转轮询的间隙用 `main::pump()` 继续抽消息，
期间 `App::busy` 防重入连点。

一次服务的数据流（跨文件主线）：

```
handle_foreground → pending(40ms 重试识别，子控件树异步就绪)
  → serve_dialog(能力探测：地址读不回即拒绝服务)
  → popup::show(列表 = sources::collect，不排除当前目录)
  → 点击行 → dialog::jump
      ① 地址栏 UIA 读回比对（原句柄优先，失效重解析——打开型导航会重建控件树）
      ② 等对话框自身回填落定(≤600ms) → 恢复原文件名 → SetForegroundWindow 拉回对话框
  → 刷新列表，浮层常驻

重聚焦自动跳转（用户决策）：handle_foreground 的 resume 分支在切回对话框时，
若 sources::collect 队首（实时枚举的最近 Explorer 位置）≠ 当前目录，走同一条
jump_and_refresh 链路自动跳转；跳转期间用户切去别的进程（按 pid 排除宿主 owner
抖动）则不重显浮层。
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
