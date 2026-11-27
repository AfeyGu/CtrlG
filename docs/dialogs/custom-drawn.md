# 自绘文件对话框

> 状态：**不适配**（v1 硬边界）。本文界定「自绘」的范围与边界，防止把本应逐软件适配的对象误当成缺陷。

## 范围界定（DESIGN 4.2 的结论）

主流框架默认走**系统原生对话框**，不属自绘：

- Electron `showOpenDialog` = native system dialog（官方文档口径）；
- Qt6 静态函数默认 native，仅 `DontUseNativeDialog` / `AA_DontUseNativeDialogs` 才用 Qt 自绘 `QFileDialog`；
- Flutter 桌面常用 `file_picker` 封装原生 `IFileDialog`。

真正自绘、需要逐软件适配的是少数：Qt 显式关原生、Java Swing `JFileChooser`、Adobe 系、部分国产软件、IDE 内部选择面板。Chromium 上传对话框走原生 `IFileDialog` 有旁证（DESIGN [17]），精确核实仍列未决。

## 硬边界（换语言/换手段都解不掉，DESIGN 4.4）

- 完全不暴露 UIA 元素的纯自绘：只剩坐标点击 / OCR / 图像匹配。主题、语言、DPI、版本任一变化即失效；OCR 与坐标点击 v1 不做、列二期候选。
- 判定成本原则：先做通用能力层（`docs/dialogs/_index.md`），覆盖率数据证明有长尾需求，再谈逐软件适配。

## 未来路径（对应 DESIGN 5.4）

- 引擎不认识具体软件；识别与操作内置为默认规则，长尾靠外置规则（GKD 思路：规则与引擎分离）。
- 补适配的工作流：托盘手动快照（UIA 树 + 截图 + 失败环节）→ 人工写规则 / 忽略规则 → 验收用例。

对某软件「弹不出浮层」时先看日志：`未识别`（签名不完整）多半是自绘或旧式；`能力不全`（读不回地址栏）是签名在但能力缺。按 `_index.md` 的适配流程处理。
