# 对话框兼容性 TODO

以真实窗口的识别、目录切换和用户确认行为为验收依据。WinShun v0.64.0 的源码与验证记录用于对照，CtrlG 的交付状态见 [类型档案](_index.md) 和 [产品进度](../../PRD.md)。

## 已复现缺陷

- [ ] **新式「选择文件夹」误接管。** 本机的 `IFileOpenDialog + FOS_PICKFOLDERS` 命中普通规则，点选后在编辑通知步骤报错，目标路径留在「文件夹」框里。专用导航接入前，验证真实选文件夹窗口不弹浮层、不改写输入框，普通「打开／另存为」仍可跳转。 [实测记录](pick-folders.md)

## 写入路线

- [ ] **验证新式系统窗口的地址栏优先。** 覆盖打开、另存为与预填文件名场景，验证地址输入框的创建、DPI 差异、点选和切回两种触发。以目标目录读回、对话框仍打开和原文件名保留为通过条件，并检查跳转后焦点。文件名框回退也要覆盖写入后失败的原值恢复。 [两种写入路线](techniques.md#目录写入的两条路线)

## 窗口覆盖缺口

- [ ] **新式「选择文件夹」**（`FOS_PICKFOLDERS`）。通过地址栏切到目标目录，保持窗口打开，用户按「选择文件夹」后宿主收到目标目录。 [WinShun 导航分派](https://github.com/LingCore/WinShun/blob/v0.64.0/src/app/platform/FileDialog.cpp#L992-L1022)
- [ ] **XP 风格的旧式「打开／另存为」**（`GetOpenFileName` / `GetSaveFileName`）。分别验证文件名框导航、当前目录读回和原文件名恢复。WinShun 有真实旧式打开窗口的记录。 [CtrlG 类型档案](legacy-comdlg32.md) · [上游实测](https://github.com/LingCore/WinShun/blob/v0.64.0/docs/dialog-compatibility.md#L27-L44)
- [ ] **旧式「浏览文件夹」树**（`SHBrowseForFolder`）。用真实树窗口验证目标展开与选中，最后由用户确认。 [WinShun 目录树分支](https://github.com/LingCore/WinShun/blob/v0.64.0/src/app/platform/FileDialog.cpp#L571-L613)
- [ ] **解压和安装路径框。** 验证 Bandizip、7-Zip、WinRAR 的解压目标框，以及 Inno Setup 的安装目录选择框。写入、读回路径后保留窗口等待用户确认。上游 Bandizip 7.36 有实机结果，7-Zip、WinRAR 有替身测试。 [解压窗口验证](https://github.com/LingCore/WinShun/blob/v0.64.0/docs/dialog-compatibility.md#L112-L131) · [Inno Setup 识别](https://github.com/LingCore/WinShun/blob/v0.64.0/src/core/PathBoxDialog.cpp#L98-L112)
- [ ] **Pulse 接管的「打开／另存为」。** 上游用真实 Pulse 1.0.62 验证了地址栏导航及保存文件名保留。 [Pulse 实测](https://github.com/LingCore/WinShun/blob/v0.64.0/docs/dialog-compatibility.md#L133-L141)
- [ ] **Blender 的独立打开、另存为与导入窗口。** 评估通过 Blender 扩展及公开 API 接入。 [WinShun 扩展与验证](https://github.com/LingCore/WinShun/blob/v0.64.0/docs/dialog-compatibility.md#L46-L74)
- [ ] **管理员权限的对话框。** 评估是否需要独立助手及可服务范围。上游助手有真实旧式打开窗口记录，管理员 AutoCAD 只有替身测试。 [上游权限边界与验证](https://github.com/LingCore/WinShun/blob/v0.64.0/docs/dialog-compatibility.md#L27-L44)
- [ ] **ArcMap／ArcGIS Pro「添加数据」。** 先在真实窗口验证能否用用户规则定位输入控件并完成导航。上游记录了规则入口，应用行为仍待实测。 [WinShun 用户规则](https://github.com/LingCore/WinShun/blob/v0.64.0/docs/dialog-compatibility.md#L76-L87)
- [ ] **Tessoa 接管的「打开／另存为」。** 验证识别与提示，评估手动复制路径的降级方式。WinShun 对该窗口提供复制路径。 [Tessoa 实测与限制](https://github.com/LingCore/WinShun/blob/v0.64.0/docs/dialog-compatibility.md#L143-L170)
