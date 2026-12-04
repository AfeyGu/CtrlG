# TOPIC-004: 规则引擎

- Created: 2026-12-04
- Updated: 2026-12-04

## Overview

识别与写侧都由规则引擎驱动。本主题记录引擎的**实现现状**（含文档写了但代码没实现的部分）、
热路径缓存约束与调规则的坑。规则格式本身见 [docs/adapters.md](../../../docs/adapters.md)。

## Key Concepts

- **方言**：`dialect: "win32"`（靠 HWND 消息）与 `"uia"`（Qt 自绘，靠 UIA 元素）。
- **内置规则**：`assets/rules/*.json` 经 `include_str!` 编入，是唯一来源。
- **用户规则**：`<exe 同目录>\rules\` 与 `%LOCALAPPDATA%\CtrlG\rules`，同 id 覆盖内置。

## Findings

### F-001: 文档写了、代码没实现的两项（verified，2026-12-04 核对）

**这是本项目最容易踩的文档陷阱：**

1. **`match.process` 无人读取。** `Matcher` 结构体有这个字段（`rules.rs:146`），但
   `matches_with_title`（`rules.rs:413`）只看 `windowClass` / `title` / `requires`。
   全仓 grep `.process` 只有 `total_commander.rs` 的 `sysinfo` 用法。
   **规则里写进程限定等于没写**，不会报错，只会静默失效。
   后果：进程限定本该防的「窗口类名谁都能注册」问题不受保护。

2. **忽略规则 `ignore.json` 未实现。** `docs/adapters.md` §1 给了优先级，源码零实现。
   放进规则目录会被当普通规则解析失败并记一条日志，不产生忽略效果。

### F-002: 改了内置规则，旧副本会压住新版本（verified）

`seed_user_rules` 只在文件不存在时写入（`if !path.exists()`），而 `effective_rules`
让同 id 用户规则覆盖内置。所以改了 `assets/rules/*.json` 后，
`<exe 同目录>\rules\` 与 `%LOCALAPPDATA%\CtrlG\rules` 里的**旧副本仍然生效**。

调试规则：先删这两处的同名文件，改完再启动。发布时也要在说明里提醒用户删旧文件
（[release.md](../../../docs/cookbook/release.md) 已记）。

### F-003: 识别热路径的三层缓存，任何一层退回每轮重解析都会出事（verified）

识别每 40ms 跑一轮。三层缓存：内置规则 `OnceLock` 静态缓存、用户规则文件按 mtime+大小缓存、
控件快照按需重建。若某层退回每轮重新解析，会因时序漂移选错目标控件。

### F-004: 多条规则命中取 `requires` 最多的一条（verified，有实测必要性）

数量相同则不接管并记日志。实测必要性：`modern-open-save` 的判据只有 DefView+IDOK，
AutoCAD 的另存为也满足它；不按「最具体」选，就会用现代规则的步骤去操作 CAD 的控件。

## Limitations

- 规则引擎不做分支与循环，动作顺序执行。复杂流程（如 WPS 切本地模式）用 `when` / `whenMissing`
  做单层条件，更复杂的逻辑表达不了。
- 忽略规则缺失意味着「非文件对话框被误识别」目前只能靠保守判据预防，没有事后排除手段。

## Unresolved Questions

- 是否补 `match.process` 匹配？补的话要多一次 `GetWindowThreadProcessId` + 进程名查询，
  在 40ms 热路径上的开销需实测。

## Related Tasks

- [T-001](../tasks/T-001-对话框覆盖收敛.md)

## Sources

- `src/rules.rs`（`BUILTIN` / `seed_user_rules` / `matches_with_title` / `most_specific`）
- `docs/adapters.md`、`docs/cookbook/release.md`
