# Total Commander 目录来源

CtrlG 读取 Total Commander（TC）的两栏当前目录。登记导出命令后，两栏后台标签也会进入浮层。TC 与资源管理器、Directory Opus 共用窗口激活顺序和路径去重。切回同一个文件对话框时，最近获焦的 TC 窗口的操作栏决定自动跳转目标。

## 启用后台标签

1. 在 TC 的「帮助 → 关于 Total Commander」查看主配置文件的路径。
2. 在主配置文件同目录创建或编辑 `usercmd.ini`。已有同名节时核对以下定义，文件里的其他命令可照常保留。

   ```ini
   [em_CtrlG_ExportTabs]
   cmd=SAVETABS2
   param="%|TEMP|\%A"
   ```

3. 打开一个「打开」或「另存为」对话框检查列表。TC 11.58 会读取新定义，CtrlG 每次刷新重新读取目录。

CtrlG 在 `usercmd.ini` 中核对上面的命令定义。使用 `wcmd_*.ini` 注册语言菜单命令的用户可将这条定义登记到 `usercmd.ini`，启用后台标签。

## 读取方式

- TC 的主窗口类为 `TTOTAL_CMD`。`WM_USER+50` 提供活动栏、两栏地址控件及位置类型。CtrlG 读取两栏当前目录，活动栏目录用于置顶和自动跳转。 [窗口查询接口与版本记录](https://www.ghisler.com/history.txt)
- `SAVETABS2` 导出两栏标签，当前操作栏在 `[activetabs]`，另一栏在 `[inactivetabs]`。CtrlG 用 `WM_COPYDATA` 调用已登记的命令，每窗口每轮单独导出。两栏选中索引用于识别导出中的当前标签，当前标签路径取自地址栏。这也覆盖允许换目录的锁定标签，因为导出可能记录锁定根目录。 [Total Commander 作者论坛](https://www.ghisler.ch/board/viewtopic.php?p=470258)
- 同一份 `.tab` 文件可同时含系统代码页编码的路径和带 UTF‑8 标记的路径。解码按系统默认 ANSI 代码页进行，不能用进程的 `CP_ACP`：CtrlG 清单声明了 UTF‑8 活动代码页，进程内 `CP_ACP` 已是 65001，按它解 GBK 字节会整行丢弃。已在 TC 11.58 x64 验证中文和包含 Emoji 的标签路径。

## 查询受限时

- CtrlG 按每个 TC 实例实际加载的配置核对导出命令。配置不可读、命令未登记，或活动栏停在压缩包等虚拟位置时，直接读取两栏可用的当前目录。导出失败时也回退到当前目录。若最近获焦的窗口没有可用的活动目录，文件对话框停在原目录，其他候选仍可点选。
- 导出依赖两个进程的 `%TEMP%` 指向同一目录。TC 11.58 实测导出目标路径中的字符还须能用 Windows 系统代码页表示。两栏当前目录仍通过 Unicode 窗口消息读取。

自动验收使用独立配置启动两个 TC 窗口，覆盖两栏标签、已知文件夹、去重、跨窗口置顶、右栏切回跳转、文件名保留和压缩包回退。 [Total Commander 验收脚本](../tests/total_commander_acceptance.ps1)
