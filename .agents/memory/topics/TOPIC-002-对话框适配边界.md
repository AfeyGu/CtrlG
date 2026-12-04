# TOPIC-002: 对话框适配边界

- Created: 2026-12-04
- Updated: 2026-12-04

## Overview

不注入的前提下，一个文件对话框最多能被做到什么程度、哪些情况一定做不到、判定顺序是什么。
任何「某软件弹不出浮层」的排查都从这里出发。

## Key Concepts

- **能力探测**：识别只确认「这是文件对话框」，还要分别确认读当前目录、写入目标、触发导航三件事
  是否可用。任一不可用即按能力不足处理。
- **三层否定判据**（同时成立才算硬边界）：无可编辑路径/文件名框、无可读路径文本（地址栏/面包屑/
  标题）、不暴露 UIA 地址或值属性。
- **注入只解决一类问题**：它解决「拿不到进程内接口指针」，不解决「这个对话框控件是什么、
  当前在哪、怎么触发导航」。因此逐软件适配的工作量无法用注入免掉。

## Findings

### F-001: AutoCAD 式经典对话框可零注入覆盖（verified，本机实测）

`#32770` + 内嵌 shell 视图 + 私有控件 id（`Edit(1001)` in `ComboBox(13006)`，面包屑 `ComboBox(13001)`）。
文件名框写「目录 + 尾分隔符」+ `WM_COMMAND(IDOK)` 可导航。已落为规则 `autocad-classic.json`。

### F-002: WPS 自绘 Qt 对话框，云端与本地模式能力不同（verified，本机实测 2026-11-28）

- **云端模式**：无面包屑，文件名框写路径无效 → 必须先用侧边栏切本地模式。
- **本地模式**：`ValuePattern` 写「目录 + 尾分隔符」+ 回车 = 导航，WPS 自己还原文件名。
- **读当前目录**：点面包屑最后一段右侧空白 → `KcfdLocNavigationLineEdit` 里是全选路径，
  读完**只按一次** Esc 退出编辑态（两次会关掉对话框）。

已落为规则 `wps-save-as.json` + `src/wps.rs`。
注意：曾有笔记把「写路径+回车不能导航」写成普遍结论，那只对云端模式成立，本地模式可导航。

### F-003: 物理键盘输入会被 IME 干扰（verified）

实测打出中文而非路径。自绘对话框只能走 UIA 写值，不能模拟键入。

### F-004: 「Listary 已适配某软件」不等于「不注入做不到」（一手+推断）

Listary 的适配有两类：往宿主对话框里塞自己的搜索栏（必须注入），和让目录跳转生效（可以不注入）。
本项目要的是后者。Bandizip / WinRAR 的「工具条集成」属于前者，对非注入路线没有参考价值。

## Limitations

- Bandizip、WinRAR、BricsCAD/ZWCAD、Adobe、Office 精简版均**未实测**，表中状态一律为「待验证」。
- WPS 结论建立在 WPS Writer 单一版本上，未验证其他组件（表格/演示）是否同构。
- 「选文件夹」型（`FOS_PICKFOLDERS`）当前会误接管，是已知缺陷，未解决。

## Unresolved Questions

- BricsCAD/ZWCAD 是否与 AutoCAD 同构？同构则一份规则可覆盖多个 CAD。
- 标准 `IFileDialog` 在国产办公软件里有无变体（替换文件名框 id）？

## Related Tasks

- [T-001](../tasks/T-001-对话框覆盖收敛.md)

## Sources

- `docs/dialogs/_index.md`、`docs/dialogs/techniques.md`、`docs/DESIGN.md` §4.4
- `assets/rules/autocad-classic.json`、`assets/rules/wps-save-as.json`、`src/wps.rs`
- 原 `.agents/notes/2026-11-28-非注入适配路线调研.md`（历史记录，已含推翻标注，非权威）
