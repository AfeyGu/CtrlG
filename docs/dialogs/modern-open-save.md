# 新式打开 / 另存为（IFileDialog）

> 平台：Windows 11 26100（24H2）。实测：2026-11-13 首测、2026-11-27 复测与 MVP 验收（`docs/pane-notes.md` §3、`docs/DESIGN.md` [16]、`tests/acceptance_test.ps1`）。
> 这也是 MVP 唯一接管并完整验收的类型；「能力矩阵」一列即实现现状（`src/dialog.rs`）。

## 识别

- 窗口类 `#32770`，可见 `SHELLDLL_DefView` + 可见 `Button(IDOK)` 为底座；文件名框按优先级三规则，歧义不接管：
  1. 可见 `Edit` (id `0x480`/1152)；
  2. 可见 `Edit`，父为可见 `ComboBox` (id `0x47C`/1148)；
  3. `FloatNotifySink` 下唯一的可见 `Edit(1001)` + 父 `ComboBox(0)` 组合，出现两个候选即放弃。
- 地址栏：可见 `ToolbarWindow32` (id 1001)，UIA `Name` 形如 `地址: C:\path`（本地化前缀，剥冒号后按绝对路径校验）。控件树里同 id 工具栏不止一个时逐个试读。
- 触发时机：前台事件驱动；子控件树异步就绪，40ms 步进重试，2s 上限（对话框内容立判会漏）。

## 能力矩阵

| 环节 | 手段 | 实测结论 |
| --- | --- | --- |
| 读当前目录 | UIA 读地址栏工具栏 `Name` → 绝对路径；已知文件夹本身只显示本地化名（「地址: 文档」），经 Shell 显示名反查补齐（`SHGetKnownFolderPath` 取路径 + `SHGetFileInfoW` 取显示名，随系统语言自适应） | 可用；两通道都失败才拒绝服务（能力探测） |
| 写目标路径 | `WM_SETTEXT` 到文件名框 `Edit`，路径带尾斜杠 | 可用；`WM_SETTEXT` 不产生编辑通知 |
| 补编辑通知 | `WM_COMMAND(MAKEWPARAM(ComboBox id, CBN_EDITCHANGE), lParam=ComboBox)` 发给 **ComboBox 的父窗口**（ComboBoxEx32） | 可用（另存为回填缓存依赖它） |
| 触发导航 | `WM_COMMAND(IDOK, BN_CLICKED, lParam=真实按钮句柄)` 发给对话框；`GetDlgItem(IDOK)` 返回真按钮 | 可用；lParam=0 与尾斜杠对打开型均非必要，仍按 Pane 全量发送 |
| 落点校验 | 地址栏读回比对（原句柄优先，失效则每 tick 重解析控件树） | 可用；这是比「文本变化」更硬的口径 |
| 恢复文件名 | 等对话框回填落定（≤600ms）后，把跳转前记录的原文件名写回 `Edit` | 可用；恢复失败视为本次跳转失败并显式告知 |

## 变体：地址栏读不回（WPS「浏览」对话框，2026-11-28 实测）

WPS 的另存为是自家 Qt 对话框（`KcfdFileDialog`，零子 HWND，无路径栏）；点其中的「浏览」会拉起一个 `#32770`，
含 `DUIViewWndClassName` / `DirectUIHWND` / `SHELLDLL_DefView`，签名能过识别，但：

- 唯一的 `ToolbarWindow32` 是「隐藏文件夹」小工具条，UIA `Name` 为空 —— **读不回当前目录**；
- `CDM_GETFOLDERPATH` 等消息返回 0（不是 comdlg32）；
- 文件名框 `Edit(1001)` 写「目录 + 尾分隔符」+ `WM_COMMAND(IDOK)` **可以导航**：对话框保持打开、文件名自动还原、不写文件。

另：WPS 自有 Qt 另存为对话框（`KcfdFileDialog`）的路径跳转**分模式**（2026-11-28 实测）：

- **云端模式**（每次打开默认停在这里，左侧「我的云文档」高亮）：把「目录 + 尾分隔符」写进文件名框后回车或点保存，
  对话框无反应、文本保留、不写文件；
- **本地模式**（先点左侧「此电脑 / 桌面 / 文档 / 下载」）：同样的写入 + 回车**会跳转**——面包屑变成目标目录、
  文件名自动还原、目标目录不产生文件，行为与 AutoCAD 一致。

读当前目录**部分可行**（更正 2026-11-28 早先判断）：面包屑在 UIA 里是可读的——
`kd::KDBreadcrumbGroup` 下是一串 `kd::KDBreadcrumb`（`CheckBoxControl`），浅路径能整串读出
（实测 `此电脑 / 磁盘 (C:) / Users / <用户名> / 文档`，段间是空名分隔项）。

限制：**深路径会被折叠成「…」**（中间段 `Name` 为空、无 `HelpText`/Legacy 值，点它不弹菜单），
所以只靠面包屑只能还原浅路径。

**深路径的正确读法（2026-11-28 用户提示后实测）**：点击最后一段右侧的空白，面包屑会切换成一个全选的路径输入框
（UIA 类名 `KcfdLocNavigationLineEdit`），`ValuePattern.Value` 直接给出**完整路径**，`Ctrl+C` 也一致；
按**一次** `Esc` 只退出编辑态，目录不变、对话框仍在（按两次 Esc 会关掉对话框，必须只按一次）。
`Ctrl+L` / `Alt+D` / `Ctrl+G` 都不能进入这个编辑态，只能用点击——点击位置由最后一段的 UIA 矩形推出，不是盲坐标。

**从云端模式切到本地模式（实测可自动化）**：侧边栏 `KcfdLocationListView` 的条目在 UIA 里 `Name` 全为空，
但都有 `BoundingRectangle`；其中分组标签高约 20–24px、可点条目高 36px。当前版本 `items[5]` 是「此电脑」，
点它的矩形中心后面包屑出现（`items[4]` 是「本地位置」标签，点了无反应）。索引随版本可能变，
实现时必须以「点击后是否出现 `kd::KDBreadcrumbGroup`」作为校验，失败就退回“提示用户手动点一下”。

结论：本地模式「可写 + 可读（读需一次点击 + 一次 Esc）」，且从云端切本地这一步也能自动化（点前要保证对话框未被遮挡）。
云端模式本身没有面包屑，读写都不可用。

处理口径：该变体属于「可写不可读」。要么按现状拒绝服务（当前行为，日志 `[能力不全]`），要么放开成
「只列候选 + 点选跳转、不自动跳转、不做幂等短路」的降级模式；后者需要产品层决策，
见 [对话框适配边界](../../.agents/memory/topics/TOPIC-002-对话框适配边界.md) F-002。

## 导航期控件树行为（两类不同，轮询必须区分对待）

- **地址栏显示规则（Win11 26100 实测）**：普通路径与已知文件夹的子目录显示完整路径
  （`地址: C:\Users\<用户名>\Documents\Alma`）；**已知文件夹本身**只显示本地化名（`地址: 文档`），
  且 UIA 全树无完整路径可翻——必须靠显示名反查。另存为对话框常默认停在「文档」，
  此场景不做反查则一律「能力不全」拒绝服务。
- **另存为**：文件名框 / 工具栏原句柄跨导航存活；IDOK 后对话框回填 `SetFileName` 预填值，恢复必须等回填落定再写，否则会被预填覆盖。
- **打开**：消费 IDOK 导航时**销毁重建**文件名框与工具栏句柄（本机实测）。盯着触发时刻捕获的句柄轮询会误判「句柄失效 / 未消费」。实现按「原句柄优先、读不回就重解析」兜底。

## 不走的路径（实测证伪或设计排除）

- E5 向该用例选取的 `Edit` 发回车未触发导航。向地址栏编辑态的输入框发回车是另一条待验证路线。 [E5 实测](../pane-notes.md#3-本机复测2026-11-27designmd-16-触发结论裁决) · [两种写入路线](techniques.md#目录写入的两条路线)
- UIA `ValuePattern::SetValue` 写地址栏 / 文件名框：控件不支持该 Pattern（实测）。
- 进程内注入 + `IFileDialog::SetFolder`：整个路线排除（DESIGN 4.3）。
- `BM_CLICK` 打真按钮、`WM_COMMAND` lParam=0、无尾斜杠：实测均可导航（E3/E4/E2），实现取 `WM_COMMAND` 定向发送，其余作对照记录，不作依赖。

## 验证

```
powershell -NoProfile -ExecutionPolicy Bypass -File tests\acceptance_test.ps1 -Mode save   # 另存为主验收：文件名保留 + 未误提交
powershell -NoProfile -ExecutionPolicy Bypass -File tests\acceptance_test.ps1 -Mode open   # 打开冒烟：导航 + 未提交
```

断言清单：地址栏到达目标目录、对话框仍开着、用户文件名保留（另存为）、宿主 `ShowDialog==Cancel`（未被误提交）、目标目录无新文件、CtrlG 日志记成功。
浮层行为（点击行=跳转且浮层保留、Esc=收起且对话框无恙、点对话框内部不收）随脚本一并驱动；
重聚焦自动跳转（切走浏览再切回 → 直达最新 Explorer 位置）每模式各有独立断言。
