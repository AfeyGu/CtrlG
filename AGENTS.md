# CtrlG 开工须知

- 方案与分层语义：先读 `docs/DESIGN.md`（L0–L5 分层、写侧消息序列、硬边界），行为争议以它为准；`docs/pane-notes.md` 是 Pane 调研与本机实测记录，`docs/UI.md` 是美化阶段的目标形态（当前未实现）。
- 对话框类型语义与适配状态：查 `docs/dialogs/_index.md`（类型总表、判据入口、适配流程）；改识别前先看你那类对话框的档案。
- 代码即分层：改哪层看 `README.md` 的文件对照表；写侧消息一律走 `dialog.rs` 的 `send/SendMessageTimeoutW`，不许引入注入。
- 动手前/收工后跑一键验证：`powershell -NoProfile -ExecutionPolicy Bypass -File tools\verify.ps1`（编译 + 单测 + save/open/savekf 三模式验收，历史踩坑全部有回归断言），通过才算没破坏核心链路。
- 平台事实与踩坑详情（CLSID、IWebBrowserApp、控件树重建、钩子重复安装等）：`.agents/notes/2026-11-27-mvp开发踩坑与裁决.md`。
- 谨慎区：`dialog.rs::jump` 的消息序列与恢复时序是实测收敛的结果，改动必须重跑两种模式的验收。
