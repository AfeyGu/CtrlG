# 对话框类型档案

> 本目录按「对话框类型」各存一份档案：识别判据、各环节服务能力、实测结论与验证入口。
> 状态与 DESIGN.md 5.3/5.6 对齐；实测日期与口径在各档案内标注。

## 类型总表

| 类型 | 识别判据（进入识别即必须满足） | MVP 状态 | 档案 |
| --- | --- | --- | --- |
| 新式打开 / 另存为（Vista+ `IFileDialog`） | `#32770` + 可见 `SHELLDLL_DefView` + 可见 `Button(IDOK)` + 文件名框三规则 | **已实现**，save/open 双模式自动化验收通过 | [modern-open-save.md](modern-open-save.md) |
| 选文件夹（`FOS_PICKFOLDERS`） | 有 DefView+IDOK，无文件名框 | 不接管（签名自然排除；提交型语义另立，见档案） | [pick-folders.md](pick-folders.md) |
| AutoCAD 私有经典对话框（图形另存为 / 选择文件） | `#32770` + 可见 `SHELLDLL_DefView` + 可见 `Button(IDOK)` + `Edit(1001)` 位于 `ComboBox(13006)` | 未实现（调研完成，读写手段均已实测） | [autocad-classic.md](autocad-classic.md) |
| 旧式（`GetOpenFileName` / `GetSaveFileName`） | `#32770`，无 `SHELLDLL_DefView` | 不识别（未 spike） | [legacy-comdlg32.md](legacy-comdlg32.md) |
| 自绘（Qt `DontUseNativeDialog`、Swing、Adobe 系等） | 无系统文件对话框 | 不适配（硬边界，见档案） | [custom-drawn.md](custom-drawn.md) |

跨类型的手段阶梯（读目录/写跳转能到哪一级、什么时候必须放弃）见 [techniques.md](techniques.md)；
每种类型最终都落成一份可配置的适配规则，格式见 [adapters.md](../adapters.md)。

识别代码只有一处：`src/dialog.rs::resolve`（判据逐句对照 Pane `FolderJumpPolicy.h`，歧义一律不接管）。
非文件对话框的 `#32770`（消息框、属性表等）在 40ms 重试期到 2s 上限后记「未识别」放弃，不弹浮层。

## 新增类型适配流程

1. **判据**：从快照（Inspect.exe）提取稳定签名，进 `resolve`；歧义不接管优先于覆盖率。
2. **能力探测**：读当前目录 / 写文件名框 / 触发导航 / 读回校验，四环节逐一定手段；任一环节读不回或写不进就拒绝服务（DESIGN 5.6），不许硬试。
3. **写侧路径**：消息序列进 `dialog.rs::jump`，定向 `SendMessageTimeoutW`，禁止注入与模拟键入（兜底除外）。
4. **验收**：为该类型补 `tests/` 用例（真实宿主 + 注入驱动 + 落点断言），通过才改类型总表状态。

权限边界（全类型一致）：`OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` 失败即不服务（DESIGN 5.6 保守口径）；UIPI 之下跨完整性级别窗口由系统拦截，产品不硬试。
