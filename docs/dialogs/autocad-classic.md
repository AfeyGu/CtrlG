# AutoCAD 经典文件对话框（图形另存为 / 选择文件）

> 实测环境：AutoCAD 2024（R24.3.152.0）、Windows 11 26100、中文界面。
> 状态：**调研完成，尚未实现**（2026-11-28）。

## 为什么现有识别不接管

AutoCAD 的「图形另存为」（`SAVEAS`）与「选择文件」（`OPEN`）都是 `#32770` + 可见 `SHELLDLL_DefView` + 可见 `Button(IDOK)`，
但文件名框是 **`Edit(id=1001)` 放在 `ComboBox(id=13006)` 里**，与 Vista `IFileDialog` 的三条文件名框规则都不匹配，
`dialog::resolve` 因此判成「无文件名框」，整类对话框不服务。

它也不是旧式 `comdlg32`：向对话框发 `CDM_GETFOLDERPATH` / `CDM_GETFILEPATH` / `CDM_GETSPEC` 一律返回 `0`。

## 实测能力（逐个手段）

| 环节 | 手段 | 结果 |
| --- | --- | --- |
| 读当前目录 | `CDM_*`（comdlg32 专用消息） | 返回 0，不支持 |
| 读当前目录 | `WM_GETISHELLBROWSER`（`0x0407`）发往 DefView | 返回空指针，AutoCAD 自己创建 shell 视图，没有浏览器宿主 |
| 读当前目录 | UIA 遍历整棵对话框树 | 只有「文件夹视图」等本地化名字，没有路径 |
| 读当前目录 | `IShellWindows` 枚举 | 未注册，只有 Explorer 与 Opus 的窗口 |
| 读当前目录 | **「保存于(I):」`ComboBox(13001)` 的条目** | 可用：条目是面包屑片段，需逐段还原 |
| 写跳转 | `WM_SETTEXT` 到 `Edit(1001)` 写「目录 + 结尾分隔符」→ `WM_COMMAND(IDOK)` | 可用：对话框导航到该目录、不写文件、保持打开 |
| 恢复文件名 | 导航后再 `WM_SETTEXT` 回原名 | 可用（另存为对话框里原值是 `Drawing1.dwg`，打开对话框里是空串） |

面包屑还原的实测样例（另存为对话框）：

```
条目：桌面 / 此电脑 / 本地磁盘 (C:) / 用户 / Afey / AppData / Local / Temp / ctrlg-cad-probe
还原：C:\Users\Afey\AppData\Local\Temp\ctrlg-cad-probe\
```

做法：取带 `(X:)` 的条目定为盘符根，其后每段用 `SHGetFileInfoW(SHGFI_DISPLAYNAME)` 比对各子目录的显示名逐级下钻。

## 若实现，需要的判据与风险

- **判据**：`#32770` + 可见 `SHELLDLL_DefView` + 可见 `Button(IDOK)` + `Edit(id=1001)` 的直接父窗口是 `ComboBox` 且其 id 为 `13006`。
  id 是 AutoCAD 私有值，换版本可能变，需允许 `13006` 之外的已知变体集，未命中就不接管。
- **写侧必须带结尾分隔符**：目录路径不以 `\` 结尾时，另存为对话框会把它当作文件名，可能真的写文件；跳转前必须先用 `is_usable_directory` 校验目录存在。
- **面包屑还原有边界**：网络路径（`\\server\share`）、库、压缩包等无盘符根的位置还原不出来，只能当作「当前目录未知」——此时照常列候选、允许点选跳转，但不做切回自动跳转。
- **保存对话框的 IDOK 是提交语义**：路径异常时可能弹错误框；跳转后必须核对面包屑是否真的变了，没变就按失败处理，不重试。
- 另存为对话框的默认文件名（如 `Drawing1.dwg`）在导航后会被路径覆盖，必须原样写回，否则用户会丢掉文件名。

## 同类实现怎么做的（调研 2026-11-28）

| 工具 | 对 AutoCAD 的支持 | 做法 | 来源 |
| --- | --- | --- | --- |
| Listary | 官方 FAQ 把 AutoCAD 列入「专门适配」名单（另有 Bandizip、WinRAR 解压、WPS） | 走 hook DLL 注入自家进程（`ListaryHook32/64.dll`），能直接改对话框内部状态 | listary.com 功能页；`docs/DESIGN.md` 引用[17] |
| Lertaro（原 SwiftList，MIT 开源） | 支持 | **不注入**：把路径写进文件名框再触发回车/确定；开发者原话「现在 CAD 的策略是在打开文件名初更新路径，回车手动切换」「在不进行 dll 注入的前提下只能这样」 | 小众软件论坛开发者回帖（2026-09） |
| QuickSwitch（gepruts，AHK） | 不支持 | 只认 Explorer / DOpus / TC / XYplorer 四种文件管理器 | 项目 README |

对本项目的意义：**不注入也能覆盖 AutoCAD**，与 Lertaro 同路；我们比它多两件事——跳转后恢复原文件名（它自己指出「保存文件时会冲掉当前文件名」是缺陷）、用面包屑还原当前目录（它没有做，因此没有切回自动跳转）。

## 验证入口

- 触发对话框：AutoCAD 里 `SAVEAS`（或 文件 → 另存为）与 文件 → 打开。
- 结构快照：`examples/shellwindows.rs` 可查 shell 窗口注册情况；对话框控件用 `GetDlgCtrlID` 逐个核对上表 id。
