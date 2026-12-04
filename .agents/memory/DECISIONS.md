# Workspace Decisions

工作目录级别、跨任务的重要决策。任务内部的决策留在对应任务文件，成为共同约定后才提炼到这里。

---

## DEC-001: 放弃 `.agents/notes/` 作为知识沉淀位置

- Date: 2026-12-04
- Status: accepted
- Scope: workspace

### Decision

本项目不再把「决定与踩坑」写进 `.agents/notes/<日期>-<名>.md`。知识按 Workspace Memory
规范分置于 `.agents/memory/`（本目录）：判断依据与边界进 topics，任务上下文进 tasks，
跨任务决策进本文件。

### Rationale

`.agents/` 整个目录在 `.gitignore` 里，而 [add-source.md](../../docs/cookbook/add-source.md)
§8 又把「决定与踩坑写进 `.agents/notes/`」列为交付清单的一项——**要求写进一个不进版本库的位置**，
新克隆的仓库拿不到任何踩坑知识。该矛盾是 notes 体系本身的问题，整理单份笔记无法修复。

### Conditions and Constraints

- **既有 4 份笔记不删除、不迁移**，原地保留作为历史记录；其权威性已被本目录取代。
- 本记忆目录已单独放出入版本库（见 [DEC-004](#dec-004-记忆目录入版本库)）；
  `.agents/` 的其余部分仍在 `.gitignore` 内。
- 仓库 docs 仍是面向使用者的权威文档；本目录服务 agent 的连续工作，不对外。

### Source

用户指令（2026-12-04）：「放弃 notes 系统，然后按照我们的笔记记忆的系统建立文件夹」。
核对证据：`git check-ignore -v .agents/notes/` → `.gitignore:2:/.agents/`。

---

## DEC-002: 三条文件名框硬判据 + 规则引擎兜底的双层识别

- Date: 2026-11-27（代码定稿），2026-12-04 补记
- Status: accepted
- Scope: workspace

### Decision

`dialog::resolve` 保留从 Pane `FolderJumpPolicy.h` 逐句移植的三条文件名框硬判据
（`Edit(0x480)` 直挂 / `Edit` 父为 `ComboBox(0x47c)` / `FloatNotifySink` 下唯一候选），
三条都不命中时交给 `from_rules` 走规则引擎。判据有歧义时一律不接管。

### Rationale

硬判据覆盖标准新式对话框，稳定且不依赖配置；规则引擎覆盖长尾（AutoCAD、WPS）。
歧义时拒绝服务而不是猜，因为**误操作的代价高于漏服务**（可能把文件存错目录）。

### Conditions and Constraints

- 并列命中（`requires` 数量相同）时不接管并记日志。
- 选文件夹型（`FOS_PICKFOLDERS`）当前会命中普通规则并误接管，是已知缺陷。

### Source

`src/dialog.rs::resolve`（含注释）、[docs/adapters.md](../../docs/adapters.md) §1、
[docs/dialogs/_index.md](../../docs/dialogs/_index.md)。

---

## DEC-003: 自动跳转只在「切离后切回」发生，且不拿列表首项兜底

- Date: 2026-11-27
- Status: accepted
- Scope: workspace

### Decision

切回同一对话框时，取「最近获焦文件管理器窗口」的活动目录作为自动跳转目标。
首次弹浮层不自动跳；目标无效（虚拟位置、判不出活动标签）就不跳。
**绝不退化为「列表第一个」**。

### Rationale

用户工作流：在另存为 → 切到文件管理器找目标 → 切回即就位。
拿列表首项兜底会在源停在虚拟位置（文件集合、FTP、压缩包）时跳到更早操作过的无关目录。

### Conditions and Constraints

- 「切走」按 pid 判定：跳转期间前台到别的进程才算，宿主 owner 的焦点抖动（同 pid）不算，
  否则打开型导航会误判用户离开、浮层不重显。
- 目标实时枚举，不用缓存。

### Source

用户决策记录（原 `.agents/notes/2026-11-27-mvp开发踩坑与裁决.md` §13，该文件已非权威）；
`src/main.rs::request_directories(resume)` 与 `show_directories`。

---

## DEC-004: 记忆目录入版本库

- Date: 2026-12-04
- Status: accepted
- Scope: workspace

### Decision

`.gitignore` 改为：

```
/target
/.agents/*
!/.agents/memory/
```

即 `.agents/memory/` 入库，`.agents/` 下的其他内容（notes、gui、dist、探针脚本）继续忽略。

### Rationale

DEC-001 认定「知识写在不进版本库的位置」是缺陷；本决策修掉这个缺陷，同时保留作者
「`.agents/` 是私有暂存区」的原意——只放出真正需要延续的那一部分。

实现上有一个 git 的硬性约束：**`/.agents/` 这种以斜杠结尾的写法会让 git 完全不进入该目录**，
此时后续任何 `!` 规则都无效。必须先写成 `/.agents/*`（不带尾斜杠，逐项匹配），
`!/.agents/memory/` 才能生效。此反例已用 `git check-ignore` 实测确认。

### Conditions and Constraints

- 入库的只有 `.agents/memory/`。`.agents/notes/` 的 4 份旧笔记、探针脚本、截图、dist 仍在本地，
  新克隆的仓库里没有它们。
- 因此**任何需要跨机器延续的结论不能只写在 notes 里**（这正是 DEC-001 的起因）。
- 记忆文件会进入公开仓库（仓库为 MIT 开源）。写入前须确认不含个人隐私信息：
  本机绝对路径如已存在于其他文档中可保留，但不得新增与项目无关的个人信息。

### Source

用户决策（2026-12-04）：「忽略 .agents，但是不忽略 .agents/memory」。
实测：`git check-ignore -v .agents/memory/INDEX.md` 在新写法下无输出（未忽略）；
`.agents/notes/2026-11-27-opus接入.md` 仍报 `.gitignore:2:/.agents/*`。

---

## DEC-005: 提权窗口不服务，只记日志不打扰

- Date: 2026-11-30
- Status: accepted
- Scope: workspace

### Decision

`OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` 失败即视为不可访问，记 `[权限不足]` 后不服务。
Arke 等以管理员身份运行的来源拿不到数据时，只在日志记一条，**不弹气泡**。

### Rationale

跨 UIPI 完整性级别发送消息是平台硬边界。`ChangeWindowMessageFilterEx` 是接收方调用的 API，
外部工具无法替目标窗口开启；唯一现实路径是自身提权或服务化，v1 不做。

### Conditions and Constraints

- 不主动弹提示、不自动提权。托盘另有「以管理员身份重启」入口。
- 若将来引入服务化，此决策需重新评估。

### Source

[docs/DESIGN.md](../../docs/DESIGN.md) §4.4、§5.6；`src/main.rs::serve_dialog`。
