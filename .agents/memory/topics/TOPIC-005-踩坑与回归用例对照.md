# TOPIC-005: 踩坑与回归用例对照

- Created: 2026-12-04
- Updated: 2026-12-04

## Overview

历史上踩过的每个坑，以及它被哪条用例钉住。改动后用 `tools\verify.ps1` 一键全测。
本表是「某个坑是否已被保护」的查询入口——修 bug 前先看这里有没有现成用例，
修完后如果原来没有，补一条并登记到本表。

测试名一律取自源码实测（`grep` 核对），不是凭记忆写的。

## Key Concepts

- **单测**：`cargo test --release`，纯逻辑，不碰真实窗口。
- **验收**：需要真实桌面与外部软件，CI 跑不了；退出码 2 = 未安装，跳过。
- **对照组**：注入类测试必须先证明注入真的发生了，否则可能整体假通过。

## Findings

### 回归对照表

| 坑（详见各主题） | 固化方式 | 用例名 / 位置 |
| --- | --- | --- |
| CLSID 尾段凭记忆写错，`CoCreateInstance` 返回 `REGDB_E_CLASSNOTREG` | 单测：coclass 必须可激活 | `sources::shell_windows_coclass_activates` |
| Win11 26100 的 Shell 项 QI 不到 `IWebBrowser2` | 单测：窗口项必须 QI 成功（无窗口则 skip） | `sources::shell_item_casts_to_webbrowserapp` |
| 已知文件夹地址栏只显示本地化名（如「文档」），`parse_address` 失败即拒服务 | 单测：任意语言系统自洽反查 ＋ 验收 `-Mode savekf` | `dialog::parse_known_folder_display_name`、`dialog::child_by_display_name_walks_a_real_directory` ＋ acceptance `savekf` |
| 地址栏形如「地址: C:\path」，盘符段可能本地化 | 单测 | `dialog::parse_absolute_with_prefix`、`dialog::drive_letter_parses_localized_drive_segments` |
| 打开型对话框导航时销毁重建 Edit/工具栏句柄，旧句柄轮询误判 `DialogGone` | 验收：open 模式全程断言（走重解析兜底路径） | acceptance `-Mode open`（§7 地址栏到达目标目录） |
| 低级键盘钩子重复安装致 Esc 静默失效 | 验收：Esc#1 只收浮层、Esc#2 才关对话框 | acceptance 全模式 §10「Esc#1 只收浮层，对话框无恙」「Esc#2 关闭对话框」 |
| 点击浮层把激活沿 owner 链转走，焦点飞到宿主隐藏 owner 窗体 | 验收：跳转后对话框必须仍是前台 | acceptance 全模式 §7「跳转后对话框保持前台」 |
| 浮层常驻 / 不去重当前目录 | 验收：跳转后浮层保留 ＋ 原地再点零污染 | acceptance 全模式 §7「跳转后浮层保留」「原地再点：地址不变、文件名未被路径污染」 |
| 恢复文件名是点击后的异步收尾（≤600ms），点完立刻读会误判 | 验收：轮询 ≤3s 再断言 | acceptance §7「用户文件名保留」 |
| PS 注入假阴性（IDOK 根本没发出，却得出「对话框只是坐着」） | 验收自身先做对照组：注入前断言对话框/浮层在场 | acceptance 前置 `Check '测试对话框已在前台'`、`Check '浮层出现'` |
| 清理脚本把用户窗口误关 / 匹配坏导致遗留窗口 | 验收：只关自己开的，按完整路径精确匹配，用完即关并核实 | acceptance §10「本轮打开的资源管理器窗口已关闭」 |
| 跳转时应校验对话框自身回填落定后再恢复文件名 | 单测：跳转结果语义 | `sources::automatic_never_falls_back_to_the_list_head`（同源纪律）、`dialog::` 相关 |
| 重聚焦自动跳转：切回时跳到最近获焦文件管理器的活动目录 | 验收：切走 → 换目录 → 切回自动到位 | acceptance §8b「切回后自动跳转到 Explorer 最新位置」「日志记录自动成功」 |
| 同窗外导航也应自动跳转 | 验收 | acceptance §8a「切回另存为后自动到达同一窗口的新目录」 |
| 列表排序与去重（MRU 倒序、激活标签打头、按路径去重保留最新） | 单测 | `sources::list_orders_by_window_mru_with_the_active_tab_first`、`sources::list_dedups_keeping_the_newest_copy` |
| Opus：全部标签进列表、只标唯一可见源的 active、虚拟位置不兜底 | 单测 | `opus::opus_paths_list_every_tab_and_mark_the_active_one`、`opus_paths_drop_the_active_mark_when_no_unique_source`、`opus_paths_keep_virtual_tabs_out_of_usable_directories`、`opus_paths_require_a_successful_paths_response` |
| TC：两栏混编码解析、ANSI 走系统代码页、不完整导出拒绝 | 单测 | `total_commander::parses_both_panes_and_their_selected_indices_with_mixed_encoding`、`decodes_ansi_paths_with_the_system_code_page_not_the_process_one`、`rejects_an_incomplete_export` |
| Arke：全部标签窗格、逐窗口标 active、正斜杠先归一、坏应答降级 | 单测 | `arke::state_reply_*`（5 条） |
| 规则：内置可解析并命中、WPS 只按类名+标题、AutoCAD 不被现代规则抢走、同 id 用户覆盖、缓存按 mtime 失效 | 单测 | `rules::builtin_rule_parses_and_matches_modern_dialog`、`wps_rule_matches_by_class_and_title_only`、`autocad_style_rule_matches_only_its_own_signature`、`user_rules_override_builtin_by_id_and_add_new_ones`、`user_rule_cache_reflects_edits_and_deletions` |
| 托盘图标按任务栏深浅切换、尺寸选最接近帧 | 单测 | `icon::both_taskbar_variants_produce_an_icon`、`icon::picks_the_frame_closest_to_the_requested_size` |

### 单测总数（2026-12-04 核对）

30 条，分布：`arke` 5、`rules` 7、`sources` 5、`dialog` 4、`opus` 4、`total_commander` 3、`icon` 2。

## Limitations

- 验收断言只覆盖本机能装上的软件。Opus / TC / Arke 未安装时整段跳过（退出码 2），
  跳过不等于通过。
- 历史上长期失败的断言（TC 滚动位置保留）见 [TOPIC-003](TOPIC-003-目录来源接入与多源排序.md) 未决问题。

## Unresolved Questions

- 没有把「单测总数」做成 CI 断言。数量变化不影响通过，因此表里的数字会随时间失真，
  核对时以 `grep -c '#\[test\]' src/*.rs` 为准。

## Related Tasks

- [T-001](../tasks/T-001-对话框覆盖收敛.md)
- [T-002](../tasks/T-002-目录来源扩展.md)

## Sources

- `src/*.rs` 的 `#[cfg(test)]` 区、`tests/acceptance_test.ps1`（段落编号 §0–§11）
- 原 `.agents/notes/2026-11-27-mvp开发踩坑与裁决.md` §12（本地历史笔记，不在版本库内）
