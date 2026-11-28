# 适配规则（引擎 + 规则）

> 定位：程序里只有引擎，具体软件的适配写成规则。内置规则与用户规则同格式，`docs/dialogs/` 里的每一种类型都对应一份规则。
> 动机：控件 id、侧边栏位置这类东西随版本漂移，写进源码必然腐化；写成规则可以改文件、可以共享、可以试跑。
> 关联：`docs/DESIGN.md` §5.4（规则引擎与快照）、`docs/dialogs/techniques.md`（手段阶梯）。

## 1. 文件与优先级

| 来源 | 位置 | 优先级 |
| --- | --- | --- |
| 忽略规则 | `%LOCALAPPDATA%\CtrlG\rules\ignore.json` | 最高 |
| 用户规则 | `%LOCALAPPDATA%\CtrlG\rules\*.json` | 中 |
| 内置规则 | 编译进程序（同格式） | 最低 |

- 用户规则按 `id` 覆盖同名内置规则；新增规则直接生效，无需重启（热加载失败只记日志，保留旧规则）。
- 多条规则同时命中：取 `requires` 条件最多的一条（最具体）；数量相同则**都不接管**并记日志——宁可漏不可错。
  （实测必要性：`modern-open-save` 的判据只有 DefView+IDOK，AutoCAD 的另存为也满足它；不按“最具体”选，就会用现代规则的步骤去操作 CAD 的控件。）

## 2. 匹配（`match`）

```json
"match": {
  "process": ["acad.exe"],
  "windowClass": "#32770",
  "requires": [
    { "kind": "win32", "class": "SHELLDLL_DefView", "visible": true },
    { "kind": "win32", "class": "Button", "id": 1, "visible": true },
    { "kind": "win32", "class": "Edit", "id": 1001,
      "parent": { "class": "ComboBox", "id": [13006] } }
  ]
}
```

- `process` 可省略（省略即任何进程），一旦写了就按可执行文件名精确比较。
- 原子条件：
  - `win32`：`class` / `id` / `visible` / `parent{class,id}`；
  - `uia`：`className` / `controlType` / `name`（支持 `^`、`$`、`*` 简单通配）。
- `requires` 为空视为无效规则，加载时拒绝。

## 3. 元素（`targets`）

规则里引用名字，运行时解析成句柄；解析失败即该步失败。

```json
"targets": {
  "filenameEdit": { "kind": "win32", "class": "Edit", "id": 1001, "parent": { "class": "ComboBox" } },
  "submit":       { "kind": "win32", "class": "Button", "id": 1 },
  "addressBar":   { "kind": "uia", "controlType": "ToolBar", "id": 1001 },
  "breadcrumb":   { "kind": "uia", "className": "kd::KDBreadcrumbGroup" },
  "modeSwitch":   { "kind": "uia", "className": "KcfdLocationListView", "itemHeight": 36, "index": 5 }
}
```

- 只允许两种定位：`win32`（类名 + 控件 id + 父链）与 `uia`（类名 / 控件类型 / 名称）。
- 不支持按屏幕坐标定位元素；坐标只在 `click` 的锚点上出现，且必须由元素矩形推导。

## 4. 读当前目录（`reader`）

按顺序尝试，第一个成功的生效；全部失败即「当前目录未知」。

| 动作 | 用于 | 实测出处 |
| --- | --- | --- |
| `readAddressBar` | 现代对话框 UIA 地址栏名称 | `modern-open-save.md` |
| `readBreadcrumb` | 面包屑逐段还原（需盘符根，按显示名解析目录） | `autocad-classic.md` |
| `readBreadcrumbEditor` | 点击面包屑末端得到全选输入框，读其值，再 `press(esc)` | WPS 实测 |
| `readValue` / `readUiaValue` | 直接读某个控件的值 | —— |

## 5. 动作（`steps`）

顺序执行，**不做循环、不做递归、不执行任意代码**。

当前实现采用**具名步骤**（下方第一组），一个名字对应一段固定语义；带参数的动作（第二组）是下一步要补的形态，用于 WPS 这类需要控件定位与按键的场景。

| 动作 | 语义 |
| --- | --- |
| `writeTargetPath` | 记下原文件名，写入「目标目录 + 尾分隔符」（实现见 `rules::run`） |
| `notifyEditChange` | 向文件名框父组合框的父窗口补发 `CBN_EDITCHANGE`（现代对话框需要，AutoCAD 不需要） |
| `triggerSubmit` | 向对话框发 `WM_COMMAND(IDOK, BN_CLICKED)` |
| `awaitNavigation` | 轮询读回当前目录 == 目标，超时即失败 |
| `restoreFilename` | 把原文件名写回文件名框 |
| `setValue(target, value)` | `value` 取 `currentFolder`（目标目录 + 尾分隔符）/ `original`（跳转前原值）/ `{ "literal": "..." }` |
| `uiaSet(target, value)` | 用 UIA `ValuePattern` 写入（Qt 自绘控件走这条） |
| `command(id, lParam)` | 发 `WM_COMMAND`，`id` 为 `IDOK`/`IDCANCEL`，`lParam` 为 `buttonHandle` 或 `0` |
| `press(key, target?)` | 真实按键（`return`/`esc`/`tab`）；`target` 给定时先点它取焦点 |
| `click(target)` | 点元素矩形中心；`anchor` 支持 `center`（默认）与 `afterLastChild`（面包屑末端） |
| `waitUntil(condition, timeoutMs)` | 轮询条件成立；超时即失败 |
| `assert(condition)` | 断言；**每份规则至少一条，否则加载时拒绝** |
| `restore` | 等价 `setValue(filenameEdit, original)` |

条件表达式是受限语法，只允许 `<来源>.<属性> ==/!= <值>`、`&&`、`||`、括号：

```
addressBar.path == currentFolder
breadcrumb.path == currentFolder
dialog.alive && filenameEdit.value == original
```

## 6. 结果语义

| 结果 | 判据 | 用户可见 |
| --- | --- | --- |
| 成功 | 强校验通过（读回路径 == 目标） | 列表刷新，日志 `[成功]` |
| 疑似成功 | 只能弱校验：`dialog.alive && filenameEdit.value == original`，且没有相反证据 | 日志 `[疑似成功]` + 托盘提示 |
| 失败 | 断言不通过 / 目标控件消失 / 对话框关闭 | 日志 `[失败]` + 气泡，**绝不静默当成功** |

**禁止**把「没有断言」当成成功；也禁止在保存类对话框里写入非目录值（引擎在 `setValue` 前强制 `is_usable_directory` 校验）。

## 7. 试跑与快照

- **保存现场**（托盘菜单）：对最后前台窗口导出 `snapshot.json`（UIA 树 + 控件 id + 类名 + 命中规则 + 失败步骤）与 `snapshot.png`。
- **试跑**：`ctrlg --dry-run <rule-id|rule.json>`，对当前对话框逐步输出「元素解析 / 读到的值 / 断言结果」，不执行写侧动作（写侧用 `--dry-run --write` 显式开启）。

## 8. 三条示例

### 8.1 现代对话框（内置）

```json
{
  "schema": 1,
  "id": "modern-open-save",
  "match": { "windowClass": "#32770", "requires": [
    { "kind": "win32", "class": "SHELLDLL_DefView", "visible": true },
    { "kind": "win32", "class": "Button", "id": 1, "visible": true } ] },
  "targets": {
    "filenameEdit": { "kind": "win32", "class": "Edit", "id": 1152 },
    "submit": { "kind": "win32", "class": "Button", "id": 1 }
  },
  "reader": [ { "action": "readAddressBar" } ],
  "steps": [
    { "action": "assert", "condition": "currentFolder.known" },
    { "action": "setValue", "target": "filenameEdit", "value": "currentFolder", "notifyEditChange": true },
    { "action": "command", "id": "IDOK", "lParam": "buttonHandle" },
    { "action": "waitUntil", "condition": "addressBar.path == target", "timeoutMs": 2000 },
    { "action": "assert", "condition": "addressBar.path == target" },
    { "action": "restore", "when": "dialog.alive" }
  ]
}
```

### 8.2 AutoCAD（经典私有对话框）

```json
{
  "schema": 1,
  "id": "autocad-classic",
  "match": { "process": ["acad.exe"], "windowClass": "#32770", "requires": [
    { "kind": "win32", "class": "Edit", "id": 1001, "parent": { "class": "ComboBox", "id": [13006] } } ] },
  "targets": {
    "filenameEdit": { "kind": "win32", "class": "Edit", "id": 1001, "parent": { "class": "ComboBox" } },
    "submit": { "kind": "win32", "class": "Button", "id": 1 },
    "breadcrumb": { "kind": "win32", "class": "ComboBox", "id": 13001 }
  },
  "reader": [ { "action": "readBreadcrumb" } ],
  "steps": [
    { "action": "setValue", "target": "filenameEdit", "value": "currentFolder", "trailingSlash": true },
    { "action": "command", "id": "IDOK", "lParam": "buttonHandle" },
    { "action": "waitUntil", "condition": "breadcrumb.path == target", "timeoutMs": 2000 },
    { "action": "assert", "condition": "breadcrumb.path == target" },
    { "action": "restore", "when": "dialog.alive" }
  ]
}
```

### 8.3 WPS（Qt 自绘，可写可读但需先切本地模式）

```json
{
  "schema": 1,
  "id": "wps-save-as",
  "match": { "process": ["wps.exe", "et.exe", "wpp.exe"], "windowClass": "Qt5QWindowIcon", "requires": [
    { "kind": "uia", "className": "KcfdFileDialog" } ] },
  "targets": {
    "filenameEdit": { "kind": "uia", "className": "kd::KDTextField" },
    "breadcrumb": { "kind": "uia", "className": "kd::KDBreadcrumbGroup" },
    "modeSwitch": { "kind": "uia", "className": "KcfdLocationListView", "itemHeight": 36, "index": 5 }
  },
  "reader": [ { "action": "readBreadcrumbEditor", "click": { "target": "breadcrumb", "anchor": "afterLastChild" }, "editorClass": "KcfdLocNavigationLineEdit", "dismiss": "esc" } ],
  "steps": [
    { "action": "click", "target": "modeSwitch", "when": "breadcrumb.missing" },
    { "action": "waitUntil", "condition": "breadcrumb.present", "timeoutMs": 1500 },
    { "action": "uiaSet", "target": "filenameEdit", "value": "currentFolder", "trailingSlash": true },
    { "action": "press", "key": "return", "target": "filenameEdit" },
    { "action": "readBreadcrumbEditor", "click": { "target": "breadcrumb", "anchor": "afterLastChild" }, "editorClass": "KcfdLocNavigationLineEdit", "dismiss": "esc" },
    { "action": "assert", "condition": "breadcrumb.path == target" }
  ]
}
```

## 8.3 用户规则（已实现）

- 目录：`%LOCALAPPDATA%\CtrlG
ules\*.json`；首次运行把内置规则各写一份过去当模板（已存在不覆盖）。
- 每次查询重新扫描该目录：**改完文件即生效，不用重启**。
- 同 `id` 时用户规则覆盖内置；新增 `id` 则追加。解析失败只记日志，不影响其他规则。
- 实现：`rules::effective_rules()` / `rules::seed_user_rules()`；单测覆盖「覆盖 / 新增 / 坏文件」三种情况。

## 8.4 方言：win32 与 uia（已实现）

- `dialect: "win32"`（缺省）：靠 HWND 与 `WM_SETTEXT`/`WM_COMMAND`，适用现代对话框与 AutoCAD。
  通用动作：`writePath` / `notifyEditChange` / `submit` / `waitPath{timeout,interval}` / `restoreFilename{ms}` / `sendMessage{msg,wparam,lparam}`；
  读路径优先 `addressBar`，没有则用 `breadcrumb`（都来自规则里的 targets 名字）。
- `dialect: "uia"`：靠 UIA 元素、鼠标与按键，适用 WPS 这类 Qt 自绘对话框；此时 `targets` 用 `kind: "uia"` + `class`。
- 匹配多了 `title`（窗口标题，字符串或数组）：自绘对话框常靠标题区分「另存为/打开」与主窗口。
- UIA 方言的**通用动作**（引擎不认识任何具体软件，一切选择来自规则）：
  | 动作 | 作用 | 关键字段 |
  | --- | --- | --- |
  | `setValue` | 给元素写值 | `element` + `value`（支持 `{target}` `{targetFolder}`） |
  | `press` | 按键 | `key`(return/esc/tab) `ms` |
  | `sleep` | 等待 | `ms` |
  | `clickList` | 列表逐个点，直到出现某元素 | `list` `skip` `minHeight` `untilExists` `whenMissing` `ms` |
  | `capture` | 读一次路径存起来 | `check.readPath` |
  | `waitUntil` | 轮询直到条件成立 | `check{exists,missing,readPath,equals}` `timeout` `interval` |
- **读路径**（`reader` / `check.readPath`）也由规则描述：`requires`(守卫元素) / `reveal.clickRight` + `reveal.offsetX` + `reveal.waitAfter`(怎么点开) / `read`(读哪个元素) / `closeKey` + `waitAfterClose`(怎么收起)。点开后没出现编辑框会自动重试一次。
- WPS 的规则文件 `assets/rules/wps-save-as.json` 就是这套动作的一个实例：切本地=`clickList`，跳转=`setValue`+`press`，确认=`waitUntil`+`equals`。改类名、改顺序、改超时都只改 json。

## 8.4 实现注意事项（验收踩出来的）

- **轮询里只做常数级工作**：内置规则必须静态缓存（`OnceLock`），不能在每轮里重新解析 JSON；
  控件快照只在需要时重建。实测把这两件事放进 30ms 轮询后，自动跳转会因时序漂移选错目标目录。
- **打开型对话框导航会重建控件树**：轮询与写回都要容忍旧句柄失效，读不到就重新解析一次再试。
- **规则选择必须按“最具体”**：`modern-open-save` 的判据太宽（DefView+IDOK），AutoCAD 的另存为也满足；
  取第一条命中会导致「现代规则的步骤 + CAD 的控件」混搭，靠巧合成功。

## 9. 覆盖边界

- 能覆盖：标准对话框、内嵌 shell 视图的私有外壳（AutoCAD）、有路径输入或有路径可读的自绘对话框（WPS 本地模式）。
- 覆盖不了：完全没有路径输入、也没有路径可读的界面（如 WPS 云端模式）——规则无法凭空造出元素。
- 不提供的动作：内存读写、注入、OCR、任意脚本、循环。坐标只能由元素矩形推导，纯盲坐标不开放（二期再议）。

## 10. 迁移计划

1. 引擎先支持内置两条（现代对话框、AutoCAD），跑通现有全部验收，证明「引擎等价于硬编码」；
2. 再加 WPS 需要的原语（`uiaSet` / `press` / `click` / `readBreadcrumbEditor`），WPS 以**外置规则**形式落地，作为第一个用户可改的样板；
3. 补「保存现场」「试跑」，把写规则的闭环打通；
4. 逐步把 `src/dialog.rs` 里的硬编码判据搬进内置规则，源码只留引擎与 Win32/UIA 原语实现。

## 11. 未决

- `assert` 条件表达式的确切语法（是否需要 `!=`、取反、超时内重试）；
- 弱校验（疑似成功）在保存类对话框里是否允许，还是必须一律失败；
- 规则热加载的失败回退粒度（整份规则丢弃 vs 逐条丢弃）；
- 用户规则的分享与版本化（是否需要 `minAppVersion`）。
