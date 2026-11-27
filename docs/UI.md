# CtrlG 浮层 UI 设计

## 原生浮层

- 面板宽 440 DIP，按显示器工作区收窄。8 DIP 圆角配系统投影，列表铺满面板，不画边框、不留内边距。浅色和深色跟随系统应用主题，高对比度模式使用系统配色。
- 每行高 36 DIP，字体按 HarmonyOS Sans SC、MiSans、Noto Sans SC、微软雅黑 UI、Segoe UI 的顺序取本机已装的第一款。目录名为 14 DIP、路径为 12 DIP，同字重，靠深浅与字号分层。悬停和选中是整行通铺的底色，不画圆角、不画虚线焦点框。长路径在单行内省略，原始路径作为跳转目标。盘符根目录显示一行。
- 最多露出 5 项，超出后用滚轮逐行滚动，界面不显示滚动条。下方放不下 5 行时改用上方空间；两侧都不足时只露出完整行。同一对话框刷新相同列表时保留滚动位置。
- 点击、滚动及刷新期间保留对话框焦点，空列表显示一行提示。

[窗口与滚动实现](../src/popup.rs) · [绘制与字体](../src/popup/appearance.rs) · [长列表验收](../tests/total_commander_acceptance.ps1)

## 应用图标

- 图形取自 Remix Icon 4.9.1 的 `send-ins-fill`，只用字形、透明底，不加底框。 [许可](../assets/RemixIcon-LICENSE.txt)
- 桌面与 exe 图标用淡蓝色 `#8AB8FA`，由 `tools/make_icon.py` 生成 `assets/app.ico`（16–256 共 8 档），`assets/app.rc` 在编译时写进可执行文件。
- 托盘图标按任务栏深浅换色：深色任务栏用白色，浅色任务栏用近黑色 `#1B1B1F`；读取 `SystemUsesLightTheme`，系统主题变化时随 `WM_SETTINGCHANGE` 现场替换。

## egui 材质方案

> 方案待评估。§1–8 描述亚克力、过滤和动画的候选方案，技术验证见 §7。外观研究来源见 §8。

## 1. 范围与口径

「外观和 Pane 一样」的精确含义是**材质语言对齐**，不是逐像素复刻。判定点五条：

1. 背板是系统亚克力（真 backdrop 采样，非半透明纯色贴图）；
2. 圆角、柔和阴影、顶部内高光边；
3. 深浅色两套、跟随系统即时切换；
4. 排版有层级（三级文字透明度、来源徽标色点）；
5. 出现有轻微回弹动画。

已知妥协（单窗路线换来的，明确接受）：

| 妥协点 | Pane 做法 | 本方案 | 观感代价 |
| --- | --- | --- | --- |
| 饱和度提升 | backdrop 采 D2D 饱和度 1.6 | DWMSBT 固定配方不可调 | 纯色背景下无感；花背景上玻璃偏灰、不如 Pane 通透 |
| 阴影出血 | 阴影画在内容外 48px 出血区 | 系统阴影贴窗口矩形 | 略硬，可接受 |
| 圆角 | 20px 自绘 | 系统圆角（约 8px） | 更收敛，接近系统浮窗而非独立卡片 |

## 2. 技术路线（定案）

- **单窗口**：winit 无边框 popup，样式 `WS_EX_NOACTIVATE | TOPMOST | TOOLWINDOW`（不抢焦点、无任务栏按钮）；egui/eframe 渲染内容。
- **背板**：`DWMWA_SYSTEMBACKDROP_TYPE = DWMSBT_TRANSIENTWINDOW`。一手：Microsoft Learn（`DWM_SYSTEMBACKDROP_TYPE` 枚举页）——「桌面亚克力最亮变体」，**最低 Windows 11 build 22621**，且官方明示材料效果可能随版本变化（配方非契约，UI 不应依赖其精确观感）。
- **圆角与阴影**：交给系统（`DWMWA_WINDOW_CORNER_PREFERENCE`，默认圆角即伴随系统阴影），不与系统对抗、不自绘裁剪。
- **为什么不用 Pane 的双 HWND**：它拆双窗是为三件事——真 backdrop 材质需 DWM 直管窗口、材质大于内容需点击穿透出血区、材质动画与内容解耦（GlassPanel.cs 注释）。本方案放弃自定义材质层、改用系统配方，三件事全部不成立，单窗成立。

### 2.1 降级矩阵（每档都是一等形态，不是异常）

| 环境 | 背板 | 备注 |
| --- | --- | --- |
| Win11 ≥ 22H2 且开「透明效果」 | DWMSBT 亚克力 | 目标形态 |
| Win11 且「透明效果」关闭 | 纯色：深 `#FF1C1C20` / 浅 `#FFF6F6F8` | 同 Pane 的 Solid 路线 |
| Win10 | 纯色（同上） | DWMSBT 最低 22621（一手）；Win10 亚克力走未文档 API，不碰 |

深浅色与透明效果两项监听系统通知切换（`WM_SETTINGCHANGE`），即时生效。

## 3. 视觉规格（令牌）

> 数值出处：Pane `src/Pane.App/Themes/Tokens.xaml`（一手，2026-11-27 clone，v1.0.0）。半透明色按 `#AARRGGBB` 直录；这些是 Pane 打磨过的成品值，不自行发明。

### 3.1 颜色

| 令牌 | 浅色 | 深色 | 用途 |
| --- | --- | --- | --- |
| text-1 | `#EB141418` | `#F0FFFFFF` | 目录名 |
| text-2 | `#9E141418` | `#A3FFFFFF` | 完整路径、分组头 |
| text-3 | `#6B141418` | `#66FFFFFF` | 提示语（如「无匹配」） |
| fill-hover | `#0B000000` | `#0FFFFFFF` | 行悬停 |
| fill-selected | `#9EFFFFFF` | `#1FFFFFFF` | 行选中 / 键盘焦点行 |
| stroke | `#14000000` | `#14FFFFFF` | 分组分隔线、内衬线 |
| 降级纯色背板 | `#FFF6F6F8` | `#FF1C1C20` | 见 2.1 |

### 3.2 材质层（画在系统亚克力之上）

| 项 | 浅色 | 深色 | 说明 |
| --- | --- | --- | --- |
| tint 校色纱 | `#6BF6F6F8` | `#6B1C1C20` | 整窗半透明矩形，校正系统亚克力与 Pane tint 层的偏差（Pane：tint 0.42） |
| 内高光边 | 基数 .75 × stops[1,.3,.1,.45] | 基数 .22 × stops[1,.6,.45,.65] | 1px **圆角矩形描边**的白色垂直渐变，顶部最亮 |
| 外描边 | 黑 `#12000000` | **不画** | 深色下黑线在亮背景像一圈框（Pane 2026-10-28 决策） |

高光边用圆角矩形 stroke 而非直线，避免压过系统圆角弧。

### 3.3 布局与字号

| 项 | 值 | 说明 |
| --- | --- | --- |
| 面板宽 | 440 DIP，按工作区收窄 | 列表行数不随宽度换行 |
| 行高 | 36 DIP | 行内：目录名（14 号 text-1）上、路径（12 号 text-2）下；左侧来源色点 |
| 可见行数 | 最多 5，滚轮逐行滚动，不显示滚动条 | 按工作区容纳的完整行数缩减，可滚到所有目录 |
| 分组头 | 12 号 text-2，上间距 8 | 「资源管理器打开的」等分组 |
| 过滤框 | 高 44 DIP，字号 16 | 美化阶段新增，关联 IME spike |
| 内边距 | 四周 12，行间 4 | |
| 来源色点 | Explorer 雾蓝 `#FF5874C9`、其他管理器 青碧 `#FF17958B`、降级 石墨 `#FF4A505C` | 8px 圆点；色值出处 Pane accent 表 |

### 3.4 动效

| 项 | 值 |
| --- | --- |
| 出现 | scale 0.94→1 + alpha 0→1，220ms，bezier(0.34, 1.36, 0.64, 1)（轻微回弹） |
| 收起 | alpha→0，120ms |
| 跟随对话框移动 | 无动画，`SetWindowPos` 直移（动画会滞后于拖动） |
| 行 hover / 选中 | 即时切换填充，无过渡 |

### 3.5 字体

- 主字体 MiSans，**不随程序分发**：启动时探测系统已安装字体（未装回落 Microsoft YaHei UI）——同 Pane 的分发策略；MiSans 再分发许可与 egui 的 ttc/index 加载能力进 spike。
- 等宽（路径中可选）Cascadia Mono → Consolas 回落。

## 4. 窗口几何与定位

- 吸附位置：对话框**下缘外 8 DIP**，右边缘与对话框右边缘对齐；下方净空不足（< 列表高 + 200 DIP）且上方更宽裕时翻到对话框上方，内容向上展开。
- 定位基准矩形用 `DWMWA_EXTENDED_FRAME_BOUNDS`（DPI 下可见边框，pane-notes.md §2.5 同源做法），坐标系按目标监视器 DPI 折算。
- 焦点与取消行为（Esc / 点外面 / 对话框销毁）沿用 DESIGN.md 5.1 L0，不因 UI 换栈而变。
- 空列表在浮层内显示一行提示，点击该行无操作。

## 5. egui 侧实现要点（方向级，细节进 spike）

- 帧内容：clear color alpha=0，窗口矩形即面板矩形，无出血；tint 纱 + 高光边为普通 egui 绘制层，叠在透明背景上，系统亚克力从「透明处」透出。
- 不抢焦点：winit 若无对应属性，创建后自行 `SetWindowLongPtr` 补 `WS_EX_NOACTIVATE`（句柄可取，兜底可靠）。
- 窗口生命周期两个候选：常驻隐藏（首次弹出零延迟，付出常驻 wgpu 上下文）vs 按需重建（常驻零占用，付出冷启动）——这是 DESIGN.md 5.5 原顾虑，spike 4 实测后定，不在本文档预设。
- 深浅色监听：`WM_SETTINGCHANGE` + 读注册表 `Personalize\AppsUseLightTheme`。

## 6. 完整态清单

| 状态 | 表现 |
| --- | --- |
| 正常 | 亚克力 + 列表 |
| 关透明效果 / Win10 | 纯色背板，其余不变 |
| 行悬停 / 选中 | 填充切换 |
| 列表超出视口 | 纵向滚动，滚至底行 |
| 过滤无匹配 | 面板内 text-3 提示「无匹配目录」 |
| 深浅色切换（浮层开着） | 即时重绘 |
| DPI / 多屏 | 目标监视器 DPI；跨屏跟随以 `SetWindowPos` 直移 |

## 7. Spike 闸门（全过才动工，任一失败回滚到原生 ListView 形态）

1. **可行性闸门**：winit `with_transparent` + wgpu alpha 通道 + DWMSBT 三者共存（是否需 `DwmExtendFrameIntoClientArea` 握手；透明窗上 backdrop 是否真的透出）。失败则本方案整体不成立。
2. 系统圆角实际半径与阴影实测记录（决定是否需要 B 档：`DONOTROUND` + 自绘圆角/双层阴影——阴影参考值：远 blur45/y17/黑.224，近 blur8/y2/黑.084，Pane s=0.7 实值）。
3. IME：过滤框中文组合态、候选窗定位（egui on Windows 的已知薄弱面）。
4. wgpu 冷启动 vs 常驻隐藏窗：首次弹出延迟实测，对照 DESIGN.md 5.5 顾虑。
5. MiSans：系统字体探测加载（ttc/index）、MiSans 分发许可核实。
6. `WS_EX_NOACTIVATE` 下 egui 输入路径（鼠标点击不激活仍能选中行）。

## 8. 参考与许可

- `learn.microsoft.com/.../dwmapi/ne-dwmapi-dwm_systembackdrop_type` — DWMSBT 枚举、最低 Win11 22621、材料非契约警告。一手。
- Pane 仓库：`Themes/Tokens.xaml`（令牌数值）、`Hosting/GlassPanel.cs`、`Hosting/SceneB.cs`（材质结构）、`App.DialogBar.cs`（定位算法）。一手。
- Pane 为 GPL-3.0：**数值、布局结构、消息序列不受版权保护，采用无碍；不得复制或改写式移植其代码**。
- 本文档内部一致性：降级纯色背板色与 3.1 表同一来源。
