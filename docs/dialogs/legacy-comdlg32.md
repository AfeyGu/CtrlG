# 旧式对话框（GetOpenFileName / GetSaveFileName）

> 状态：**未接管**——识别签名不满足（无 `SHELLDLL_DefView`），落到「未识别」日志。本文是 spike 前的事实底账与待验证清单。

## 识别特征

- 类名同为 `#32770`，但没有 `SHELLDLL_DefView` / DirectUI 视图层，文件名框是直接挂在对话框上的 `Edit`（旧控件 ID 链待实测核实）。
- 因缺少 DefView，`src/dialog.rs::resolve` 判为 `NotDialog`，2s 重试后记「未识别」放弃。

## 与新式的关键差异（决定 spike 顺序）

- **没有地址栏工具栏**：新式的「读当前目录」与「落点校验」都建立在 `ToolbarWindow32(1001)` 的 UIA Name 上，旧式没有对应物。旧式可能需要：读当前目录改用别的控件信号（或干脆不做「排除当前目录」），落点校验退回「文件名框文本变化」口径（Pane 的方案）。两个环节都要单独设计。
- 写路径与触发（`WM_SETTEXT` + `CBN_EDITCHANGE`? + `WM_COMMAND(IDOK)`）在旧式上**未实测**；E 系列实验（`docs/pane-notes.md` §3）全部跑在新式上。

## 待验证清单（对应 DESIGN.md 未决 5）

1. 旧式 `#32770` 的完整控件链与文件名框控件 ID（本机可用 WinForms `OFN_ENABLEHOOK`? 不必——直接用 32 位兼容宿主或老应用采样，Inspect.exe 抓快照）。
2. `WM_SETTEXT` → IDOK 在旧式上的行为：目录路径被解析为导航，还是被按文件名提交（旧式没有 `IFileDialog` 的目录语义，大概率不同）。
3. 旧式上 `CBN_EDITCHANGE` 的接收方与必要性。
4. 无地址栏时的落点校验口径（文本变化 + 视图就绪，或窗口关闭判定）。
5. 读当前目录的替代手段，能否支撑「排除当前目录」。

## 启用条件

以上清单全部有实测结论之前，本类型保持不接管；启用需在 `resolve` 加独立判据 + 能力矩阵补全 + 新验收用例（`tests/` 下按 `_index.md` 的适配流程走）。
