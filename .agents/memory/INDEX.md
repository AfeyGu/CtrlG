# INDEX

Last updated: 2026-12-04

## Workspace

CtrlG：Windows 托盘工具，在「打开 / 另存为」对话框旁吸附目录浮层，点击即跳转。
零注入，单线程 STA，识别与写侧由规则引擎驱动。操作手册见根目录 [AGENTS.md](../../AGENTS.md)。

本目录只存 **AGENTS.md / PRD.md / docs/ 不适合放的东西**：判断依据、失败经验、未验证假设、
任务上下文。面向使用者的结论仍以 `docs/` 为准。

核心文件：[WORKSPACE.md](WORKSPACE.md)（共同背景与约束） · [DECISIONS.md](DECISIONS.md)（跨任务决策）

## Active Tasks

| ID | 名称 | 状态 | 文件 | 关联主题 |
| --- | --- | --- | --- | --- |
| T-001 | 对话框覆盖收敛 | active | [tasks/T-001-对话框覆盖收敛.md](tasks/T-001-对话框覆盖收敛.md) | TOPIC-001, TOPIC-002, TOPIC-004, TOPIC-005 |
| T-002 | 目录来源扩展 | active | [tasks/T-002-目录来源扩展.md](tasks/T-002-目录来源扩展.md) | TOPIC-003, TOPIC-005 |

## Other Tasks

暂无。

## Topics

| ID | 名称 | 文件 | 简介 |
| --- | --- | --- | --- |
| TOPIC-001 | 前后台与焦点时序 | [topics/TOPIC-001-前后台与焦点时序.md](topics/TOPIC-001-前后台与焦点时序.md) | owner 链焦点转移、前台锁、跳转尾部拉回对话框 |
| TOPIC-002 | 对话框适配边界 | [topics/TOPIC-002-对话框适配边界.md](topics/TOPIC-002-对话框适配边界.md) | 不注入能到什么程度、硬边界判据、各软件实测状态 |
| TOPIC-003 | 目录来源接入与多源排序 | [topics/TOPIC-003-目录来源接入与多源排序.md](topics/TOPIC-003-目录来源接入与多源排序.md) | MRU、去重、两处静默失准接线、各源超时 |
| TOPIC-004 | 规则引擎 | [topics/TOPIC-004-规则引擎.md](topics/TOPIC-004-规则引擎.md) | 方言、缓存约束、文档与实现不一致项 |
| TOPIC-005 | 踩坑与回归用例对照 | [topics/TOPIC-005-踩坑与回归用例对照.md](topics/TOPIC-005-踩坑与回归用例对照.md) | 每个坑被哪条单测/验收钉住；修 bug 前先查这张表 |

## Important Decisions

- **DEC-001**：放弃 `.agents/notes/`，知识改存本目录（notes 目录被 gitignore，进去等于丢失）。
- **DEC-002**：三条文件名框硬判据 + 规则引擎兜底，歧义不接管。
- **DEC-003**：自动跳转只在切离后切回发生，不拿列表首项兜底。
- **DEC-004**：`.agents/memory/` 入版本库，`.agents/` 其余仍忽略（注意 `/.agents/` 尾斜杠会让 `!` 失效）。
- **DEC-005**：提权窗口不服务，只记日志不打扰。

## Recently Updated

- 2026-12-04：建立记忆系统；从 4 份旧笔记提炼主题与任务，
  修正两处已被推翻的旧结论（浮层 UIA 可读性、WPS 本地模式可导航）；
  新增 TOPIC-005（踩坑→回归用例对照），仓库内 4 处指向 notes 的死链改指向本目录。

## Archive

暂无。

## 已知问题（不影响使用，但需留意）

1. `.agents/` 下的其他内容（notes、gui、dist、探针脚本）仍在 gitignore 内，新克隆的仓库没有它们。
   需要跨机器延续的结论必须写进本目录，不能只写在 notes 里。见 DEC-001、DEC-004。
2. 仓库内指向记忆系统的链接（`AGENTS.md`、`docs/cookbook/add-source.md` §8、
   `docs/dialogs/modern-open-save.md`、`tools/verify.ps1`）**在 `.agents/memory/` 入库之后才能生效**。
   若哪天把记忆目录移出仓库，这些链接会同时失效，需一并回退。
