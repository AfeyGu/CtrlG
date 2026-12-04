# TOPIC-001: 前后台与焦点时序

- Created: 2026-12-04
- Updated: 2026-12-04

## Overview

Win32 前后台切换、`SetForegroundWindow` 抢前台限制、焦点在 owner 链上的转移——这些在本项目
反复制造「功能对但断言失败」的假象。本主题汇总已实测的机理与对策，供任何涉及前台判定的改动参考。

## Key Concepts

- **owner 链转移**：点击一个 `WS_EX_NOACTIVATE` 的浮层，激活不会凭空消失，而是沿 owner 链
  转给对话框宿主的隐藏窗体。表现是「点完浮层，焦点不见了」。
- **前台锁**：系统拒绝非交互进程的程序化抢前台。`SetForegroundWindow` 返回成功也不代表真的到手，
  必须回读 `GetForegroundWindow()` 断言。
- **假 Alt 技巧**：先 `keybd_event(VK_MENU, 0, KEYEVENTF_KEYUP, 0)`（松开态的 Alt）再
  `SetForegroundWindow`，可绕过前台锁。

## Findings

### F-001: 跳转尾部必须把对话框拉回前台（verified，2026-11-27 实测）

点浮层后前台变成宿主的隐藏 owner 窗体（`WindowsForms10.Window`，与对话框同 pid）。危害有两点：
用户点完无法直接继续输入文件名；浮层常驻的重显判定失败。

解法：`dialog.rs::jump` 尾部（恢复文件名之后、返回前）`SetForegroundWindow(dialog)`。
Pane 源码同一位置也有这一行——当初实现时当作多余代码删掉过，是误删。

### F-002: 「用户切走了」按 pid 判，不按窗口句柄（verified）

跳转期间宿主 owner 的焦点抖动与对话框同 pid，若按句柄比较会误判用户离开、导致浮层不重显。
`main.rs::handle_foreground` 中 `switched_away = pid != 0 && pid != s.pid`。

### F-003: 验收脚本必须自己断言前台到手（verified）

非交互运行下 `SetForegroundWindow` 常被拒。脚本若不回读前台，测试可能整体假通过
（窗口没到前台，点击落在别处，断言却因为别的原因碰巧成立）。

## Limitations

- 以上均在 Windows 11 26100 单屏实测；多屏、DPI 混合未验证。
- 假 Alt 技巧依赖前台锁的具体实现，未来 Windows 版本可能失效；失效表现是前台始终拿不到，
  脚本断言会失败（不是静默错误）。

## Unresolved Questions

- 浮层用 `WS_EX_NOACTIVATE` 避免抢焦点，但点击仍会触发 owner 链转移，是否有更干净的窗口样式组合未验证。

## Related Tasks

- [T-001](../tasks/T-001-对话框覆盖收敛.md)

## Sources

- `src/dialog.rs::jump` 尾部、`src/main.rs::handle_foreground`
- 原 `.agents/notes/2026-11-27-mvp开发踩坑与裁决.md` §11、§13（历史记录，已非权威）
- `tests/opus_acceptance.ps1` 的激活断言
