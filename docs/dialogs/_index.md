# 对话框类型档案

> 本目录按「对话框类型」各存一份档案：识别判据、各环节服务能力、实测结论与验证入口。
> 状态与 DESIGN.md 5.3/5.6 对齐；实测日期与口径在各档案内标注。

## 类型总表

| 类型 | 识别判据（进入识别即必须满足） | MVP 状态 | 档案 |
| --- | --- | --- | --- |
| 新式打开 / 另存为（Vista+ `IFileDialog`） | `#32770` + 可见 `SHELLDLL_DefView` + 可见 `Button(IDOK)` + 文件名框三规则 | **已实现**，save/open 双模式自动化验收通过 | [modern-open-save.md](modern-open-save.md) |
| 选文件夹（`FOS_PICKFOLDERS`） | 本机样本有 `SHELLDLL_DefView`、`IDOK` 和直接挂在对话框下的 `Edit(0x480)` | 待支持，已复现误接管 | [pick-folders.md](pick-folders.md) |
| AutoCAD 私有经典对话框（图形另存为 / 选择文件） | `#32770` + 可见 `SHELLDLL_DefView` + 可见 `Button(IDOK)` + `Edit(1001)` 位于 `ComboBox(13006)` | 已接入内置规则 | [autocad-classic.md](autocad-classic.md) |
| 旧式（`GetOpenFileName` / `GetSaveFileName`） | `#32770`，无 `SHELLDLL_DefView` | 不识别（未 spike） | [legacy-comdlg32.md](legacy-comdlg32.md) |
| 应用自绘窗口 | 按应用验证控件签名与可访问的路径输入 | WPS 本地文件模式已接入，其他应用逐一验证 | [custom-drawn.md](custom-drawn.md) · [WPS 规则](../../assets/rules/wps-save-as.json) |

写入路线与适配流程见 [手段阶梯](techniques.md)，规则格式见 [adapters.md](../adapters.md)。待验证窗口见 [兼容性 TODO](TODO.md)。

识别代码只有一处：`src/dialog.rs::resolve`（判据逐句对照 Pane `FolderJumpPolicy.h`，歧义一律不接管）。
非文件对话框的 `#32770`（消息框、属性表等）在 40ms 重试期到 2s 上限后记「未识别」放弃，不弹浮层。

## 新增类型适配流程

1. **判据**：从快照（Inspect.exe）提取稳定签名，进 `resolve`；歧义不接管优先于覆盖率。
2. **能力探测**。分别确定读当前目录、写入目标、触发导航和校验落点的方式。能力不足时按设计降级。 [两种写入路线](techniques.md#目录写入的两条路线) · [安全与失败处理](../DESIGN.md#56-安全与失败处理)
3. **写侧路径**：消息序列进 `dialog.rs::jump`，定向 `SendMessageTimeoutW`，禁止注入与模拟键入（兜底除外）。
4. **验收**：为该类型补 `tests/` 用例（真实宿主 + 注入驱动 + 落点断言），通过才改类型总表状态。

权限边界（全类型一致）：`OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` 失败即不服务（DESIGN 5.6 保守口径）；UIPI 之下跨完整性级别窗口由系统拦截，产品不硬试。
