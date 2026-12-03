# 选文件夹对话框（FOS_PICKFOLDERS）

> 新式选文件夹窗口**待支持**。本机复现了误弹浮层和跳转失败后路径残留。

## 本机实测

- 用 `IFileOpenDialog` 设置 `FOS_PICKFOLDERS` 打开真实新式选择器。窗口含可见的 `SHELLDLL_DefView` 和 `Button(IDOK)`，且有直接挂在对话框下的可见 `Edit(0x480)`，即「文件夹」输入框。CtrlG 把它当成普通文件名框并弹出浮层。 [识别代码](../../src/dialog.rs)
- 点选一项目录后，`modern-open-save` 已写入目标路径，通知 `CBN_EDITCHANGE` 时失败。规则在触发 `IDOK` 和恢复输入之前退出。对话框仍开着，目标路径留在待确认的「文件夹」框中。 [规则步骤](../../assets/rules/modern-open-save.json) · [写入与编辑通知](../../src/rules.rs)
- 同机的 Windows PowerShell 5.1 `FolderBrowserDialog` 探针弹出 `SHBrowseForFolder` 目录树。新式选择器的回归用例须直接创建 `IFileOpenDialog + FOS_PICKFOLDERS`。

## 识别与导航方案

WinShun 结合新式控件布局、文件名组合框与顶层 `Edit(0x480)` 区分打开、另存为和选文件夹。CtrlG 需要在真实三类窗口上验证这一组合特征。Pane 还有比对 `comdlg32.dll` 本地化按钮文本的做法。 [WinShun 类型识别](https://github.com/LingCore/WinShun/blob/v0.64.0/src/app/platform/FileDialog.cpp#L852-L873) · [Pane 调研](../pane-notes.md#25-浮条跟随)

「选择文件夹」按钮会把当前选择交给宿主并关闭窗口。目录跳转走地址栏，读回目标目录后保持窗口，由用户最后确认。地址栏无法导航时结束本次操作。误接管修复与专用导航的验收见 [兼容性 TODO](TODO.md)。 [WinShun 目录跳转分派](https://github.com/LingCore/WinShun/blob/v0.64.0/src/app/platform/FileDialog.cpp#L992-L1022)
