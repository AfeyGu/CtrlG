# TOPIC-003: 目录来源接入与多源排序

- Created: 2026-12-04
- Updated: 2026-12-04

## Overview

「取候选目录列表」这一层的通用规则，以及新增一个文件管理器来源时必须注意的**会静默失准**的接线点。
操作手册见 [docs/cookbook/add-source.md](../../../docs/cookbook/add-source.md)，本主题只记
「为什么」和踩过的坑。

## Key Concepts

- **多源平权**：资源管理器、Directory Opus、Total Commander、Arke 无高低之分，各自贡献目录。
- **MRU 近似**：不持久化历史，只记窗口激活顺序（`App::mru` + `App::last_manager`），
  触发时刻才枚举各源路径。
- **`Directory`**：`{ hwnd, path, active }`。`hwnd` 必须顶层句柄，`active` 按**每个窗口各自**标。

## Findings

### F-001: 两处接线会静默失准，不报错（verified）

1. 新源的窗口类名要加进 `main.rs::handle_foreground` 的 MRU 白名单。
   漏了 → 它永远排不上序，切回时也不自动跳转，但**没有任何报错**。
2. `Directory.hwnd` 填成子控件句柄 → 该窗口永远进不了 MRU，同上静默失准。

这两个是本项目最危险的改动点：功能半死且无日志。

### F-002: `active` 必须逐窗口标，不能只保留前台窗口（verified，曾写错）

Arke 接入时最初写成「只保留前台窗口那一条」，评审指出这会让切回后台窗口时没有目标。
正确做法：每个窗口标自己「激活标签的活动窗格」，后台窗口也标；用哪个窗口交给 `last_manager` 决定。

### F-003: 正斜杠路径必须**先归一、再判定**（verified，曾写错）

Arke 原样返回传入的分隔符（`open` 用正斜杠，`state` 回来就是 `C:/Users/me`），
而 `dialog::is_abs_path` 要求盘符后是反斜杠。

曾把归一写在判定之后——等于没修，因为判定仍拿原串，整条路径被静默丢弃，
**看起来像「这个源没数据」**，很难查。已用 `%SystemRoot%` 正斜杠形态的单测钉住。

### F-004: 各源的查询超时上限（verified）

| 源 | 上限 | 实测 |
| --- | --- | --- |
| Directory Opus | 800ms | 中位 47ms（受限于外部进程启动） |
| Total Commander | 150ms | 每轮处理一个窗口，留出消息循环机会 |
| Arke | 150ms | 应答 0.5ms |

有界是硬要求：查询必须在定时器里轮询，不许卡住消息循环。

### F-005: Arke 的应答是同步的，且会重入（verified）

Arke 在**处理我们这条 `WM_COPYDATA` 期间**把应答回发本窗口。两个后果：

- 发送时**不能带 `SMTO_BLOCK`**（双方互等到超时）；去掉后 0.5ms 拿到。
- 应答会重入 `tick_directory_query`。必须先把查询从 `App` 里 `take()` 出来再发送，
  重入的那一层拿不到就直接返回。

### F-006: 多源并存会破坏既有验收脚本的隐含前提（verified）

列表首项由「最近获焦文件管理器窗口」决定。Arke 接入后 `opus_acceptance.ps1` 偶发失败——
脚本没把 Opus 切到前台就断言首项是自己。补 `Activate $listerHwnd` 后连跑 3 轮全过。
每加一个源都要复核已有脚本的这类前提。

## Limitations

- 同一窗口内多个标签之间的先后无法精确区分，按标签顺序 / Z 序兜底。
- Opus 偶发 800ms 内不返回（约四分之一轮次），改动前的提交上同样复现，属既有问题。
- TC 的「列表刷新后保留滚动位置」断言在历史上 3/3 失败，与 `docs/UI.md` 措辞需对齐，未解决。

## Unresolved Questions

- 资源管理器多标签的活动标签识别未验证（`IShellWindows` 只给窗口级信息）。

## Related Tasks

- [T-002](../tasks/T-002-目录来源扩展.md)

## Sources

- `src/sources.rs`、`src/opus.rs`、`src/total_commander.rs`、`src/arke.rs`
- `docs/dopus-notes.md`、`docs/total-commander.md`、`docs/arke.md`
