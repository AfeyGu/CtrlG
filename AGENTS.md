# CtrlG

CtrlG 在 Windows 托盘常驻，帮助「打开 / 另存为」对话框复用资源管理器目录。

接手先查当前进度、验收基线和下一步候选。功能状态、下一步或验收结论变化时同步更新进度页。 [PRD.md](PRD.md)

对话框覆盖缺口与验收条件见 [兼容性 TODO](docs/dialogs/TODO.md)。

实现细节按任务查阅。 [整体设计](docs/DESIGN.md) · [对话框类型档案](docs/dialogs/_index.md) · [界面方案](docs/UI.md) · [新增目录来源](docs/cookbook/add-source.md) · [发布流程](docs/cookbook/release.md)

## 常用命令

```powershell
cargo build --release                                    # 构建，产物 target\release\ctrlg.exe（双击常驻托盘）
cargo build                                              # debug 构建；单跑 tests\acceptance_test.ps1 不带 -ExePath 时用它
cargo test --release                                     # 全部单测
cargo test --release shell_item                          # 只跑名字匹配的单测（如 shell_item / parse_known）
cargo fmt --check                                        # CI 会查，提交前先跑
cargo run --example shelltest                            # Shell 窗口枚举诊断样例
powershell -NoProfile -ExecutionPolicy Bypass -File tools\verify.ps1          # 编译、单测、三模式对话框 + Opus / Total Commander / Arke 验收
powershell -NoProfile -ExecutionPolicy Bypass -File tests\acceptance_test.ps1 -Mode save   # 单模式验收（open / savekf 同理）
```

运行期日志一行一条：`%LOCALAPPDATA%\CtrlG\ctrlg.log`（`cargo run` 时 stderr 同步输出）。
排查只看 tag：`识别 / 未识别 / 能力不全 / 权限不足 / 弹出 / 成功 / 自动成功 / 疑似成功 / 失败 /
降级 / 无目录 / 隐藏` 走主流程，`规则` 记规则接管与等待超时，`WPS` 记自绘对话框分支。

改动后运行 `tools\verify.ps1`。「哪个坑被哪条用例钉住」查
[踩坑与回归用例对照](.agents/memory/topics/TOPIC-005-踩坑与回归用例对照.md)；
本机早期更细的历史笔记在 `.agents/notes/`（不在版本库内，新克隆的仓库没有）。

验收脚本有真实副作用，动手前先看清：`tests\acceptance_test.ps1` 会 `Stop-Process -Name ctrlg`
**杀掉正在运行的 CtrlG**，再起 Explorer 窗口、用真实鼠标点浮层；Opus / Total Commander / Arke
三个专项脚本会操作本机已打开的那些程序（收尾纪律见 [新增目录来源](docs/cookbook/add-source.md) §6.2）。
因此验收只在能拿到真实前台的本地桌面跑，且跑之前确认用户没有正在用这些程序。

产品名叫 CtrlG 但**不提供任何全局快捷键**，交互全靠自动弹出与点击；命名是历史遗留。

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

识别与写侧都受规则引擎支配，不是硬编码：`dialog::resolve` 保留三条文件名框硬判据（Pane 移植）
加 `from_rules` 兜底，`dialog::jump` 是「命中规则即走 `rules::run`，否则走内置实现」。命中后写哪个
控件、发什么消息、什么算成功全由 json 描述——加软件支持优先改规则文件，别加分支。

- 内置规则用 `include_str!` 编进程序，`assets/rules/*.json` 是唯一来源；用户规则在 exe 同目录
  `rules\` 与 `%LOCALAPPDATA%\CtrlG\rules`，改完即生效。新增内置规则要同时改 `BUILTIN` 与
  `seed_user_rules` 里的 `files` 表，两者按下标一一对应。 [规则格式](docs/adapters.md)
- 同名用户规则按 id 覆盖内置，且 seed 只在文件不存在时写入：改了 `assets/rules/*.json` 后
  `<exe 同目录>\rules\` 和 `%LOCALAPPDATA%\CtrlG\rules` 里的旧副本仍会压住新版本。调试规则
  先删这两处的同名文件，改完再启动。
- 规则文档写了、代码**没实现**的两项，别照文档假设它们生效：`match.process` 无人读取（
  `matches_with_title` 只看 `windowClass`/`title`/`requires`，所以进程限定条件等于没写）；
  忽略规则 `ignore.json` 未实现，放进规则目录只会被当普通规则解析失败并记日志。
- 识别每 40ms 跑一轮：内置规则静态缓存（`OnceLock`）、文件按 mtime+大小缓存、控件快照按需重建，
  任何一环退回每轮重新解析都会因时序漂移选错目标目录。
- 多条规则同时命中时取 `requires` 最多的一条，数量相同则不接管并记日志（宁可漏不可错）。

目录来源有两处**不报错、只静默失准**的接线：新源的窗口类名要加进 `handle_foreground` 的 MRU
白名单（漏了则它永远排不上序、切回时不自动跳），`Directory.hwnd` 要填顶层句柄、`active` 要按每个
窗口各自标（含后台窗口）。改完对照检查这两处。 [新增目录来源](docs/cookbook/add-source.md)

写侧纪律：对目标对话框只发定向 `SendMessageTimeoutW`（`dialog.rs::send`），禁注入。
无 HWND 控件链的自绘对话框（WPS 这类 Qt 窗口）才走 UIA 写值——`uia.rs` 的
`set_value` / `click` / `key` 只服务 `wps.rs` 与规则引擎的 uia 方言，正常 `#32770` 窗口仍只用消息。
改 `dialog.rs::jump` 的消息序列/恢复时序前先读踩坑笔记。

构建：`build.rs` 嵌应用清单（声明 comctl32 v6，缺了 ListView 没有 UIA provider，浮层对读屏不可见）
与 exe 图标（`assets/app.ico` ← `tools/make_icon.py`）。CI 只跑 build + test + `cargo fmt --check`；
需要真实桌面和外部软件的验收一律本地跑（退出码 2 = 未安装，跳过）。

## 平台事实（Win11 26100 实测，反直觉且已进回归用例）

- Shell 窗口项 QI 不到 `IWebBrowser2`（E_NOINTERFACE），取 `HWND/LocationURL` 须走 `IWebBrowserApp`。
- 对话框停在已知文件夹（如「文档」）时地址栏只显示本地化名，`parse_address` 经显示名反查补齐。
- 打开型对话框消费 IDOK 时销毁重建 Edit/工具栏句柄，轮询句柄必须容忍失效。
- 点浮层会把激活沿 owner 链转移走，跳转尾部必须 `SetForegroundWindow` 拉回对话框。
- DOpusRT `paths` 一次返回全部标签（含后台标签），`active_tab` 标记各栏当前可见的那条；双栏 `tab_state=1` = 源栏，单栏下 `tab_state` 是跨窗口的 source/destination/off 状态，不能用它挑栏：先看「该窗口可见标签是否唯一」，再才用 `tab_state=1` 区分双栏。
- Total Commander 通过窗口消息读取活动栏和当前目录，后台标签使用 `SAVETABS2`。锁定标签的导出路径可与当前地址不同，压缩包作为活动位置时导出会弹错误。 [Total Commander 接入](docs/total-commander.md)
- Arke 的应答是**同步**到达的（它在我们处理 `WM_COPYDATA` 期间把应答回发本窗口）：发送时不能带
  `SMTO_BLOCK`（会互等到超时），且必须容忍重入——`tick_directory_query` 先把查询从 `App` 里
  `take()` 出来再发送，重入的那一层拿不到就直接返回。 [Arke 接口](docs/arke.md)
- 本进程清单声明 UTF-8 活动代码页，`CP_ACP` 是 65001。解析外部程序写出的 ANSI 文本（如 TC 的 `.tab`）必须用系统默认 ANSI 代码页；`GetLocaleInfoW` 的返回串带结尾 NUL。
