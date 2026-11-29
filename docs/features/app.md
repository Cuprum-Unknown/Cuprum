# 应用与设置

状态与其他领域见[功能索引](../FEATURES.md)。

### A. 应用外壳与导航

- **A1 (P0)** 左侧栏由 `shell/nav.rs` 的 `NAV` 表驱动：Hub Home（默认页）、模组组（Nexus Dashboard / Remote Mods / Local Mods / 模组档案，父节点只折叠/展开、不切页）、Multiplayer、Settings、About；折叠状态只在本次运行内保留（不落盘）。折叠/展开是一次 NSH 原生布局动画（`animate_layout` + `LayoutTransition::spring`）：宽度在 176px 与 44px 之间插值，响应 220ms、阻尼比 0.8，快速连点从当前帧重新收敛，不再用定时器阶梯跳变。页面身份是稳定 id，不依赖索引；子页的页头与状态栏显示「模组 / <子页>」两段路径。Credits 不进侧栏，由 Hub Home 打开。每次切页重建页面实例（读最新设置，等价于“切页即刷新”）。
- **A2 (P0)** 标题栏：无系统边框，自绘 40px HUD 条——左侧品牌块、CUPRUM 与版本，中间状态点与 `///`，右侧最小化/最大化/关闭；空白区可拖动窗口，按钮区不拖动。启动游戏在侧栏页脚，反馈问题在 About 页。
- **A3 (P0)** 底部状态栏：单一 status 文本，由各页面与外壳写入（“Game folder detected.”、“Asked Steam to launch Casualties Unknown.”、“Could not launch: …” 等）。
- **A4 (P1)** 侧栏底部显示 `v{version}`；3 秒内点击 5 次打开开发者控制台（Debug 页/窗口）。这是隐藏入口，不走设置。
- **A5 (P2)** 彩蛋：需在设置中开启 Easter Eggs 才生效（默认关，首次启动写一次 Initialized 标记，避免“默认开”误判）；含一段固定外链跳转与吉祥物点击计数。
- **A6 (P1)** 窗口：不用系统标题栏（`WindowFrameStyle::None`），自绘标题栏加 8 条边缘/角落缩放热区；像素壳（纯黑底、1px 白描边双框、方角导航条、无圆角无阴影），规格见 O。
- **A7 (P0)** 全局缩放：1x/2x/3x（默认 2x）整数倍，作用到整个窗口（继承），启动时应用、改设置即时应用；不提供任意字号。
- **A8 (P1)** 启动流程：读设置 → 应用界面缩放（1x/2x/3x）→ 装载缓存公告并渲染 → 公告过期则后台刷新 → 启动下载监视器 → 游戏路径为空则自动检测（≤20s，失败弹检测对话框可跳设置）；首次启动由设置向导承接（A10），向导打开时跳过本次自动检测；向导跳过或完成后仍为空则不再自动检测，可在设置页手动检测。
- **A9 (P1)** 单实例行为：当前实现无单实例锁（不实现也可），但下载监视器必须只跑一份。
- **A10 (P1)** 设置向导：首次启动（`setupCompleted` 为 false 且游戏路径为空）打开六步向导——欢迎 → 游戏目录 → BepInEx（只读）→ 下载目录 → 外观 → 完成；顶部显示 Step n/6，底部 Back / Next / Skip，完成页按钮为 Finish。每步 Next 即时保存，`setupCompleted` 只在 Finish / Skip 时写入；Esc 等同 Skip，不二次确认。设置页可随时重新打开（P9）。
- **A11 (P1)** 关于页：产品名与版本、项目源码、反馈问题、许可证全文三个外链；链接只接受 HTTPS，经 Hub 交给系统浏览器打开；页面注明非官方且与 Nexus Mods、游戏开发者无隶属关系。
- **A12 (P0)** 任务中心：右侧窄入口悬停或键盘聚焦时展开，激活后打开独立滚动的侧抽屉。拖动抽屉左缘可调节宽度，聚焦手柄后也可用左右方向键，本次运行内记住宽度。按需处理、进行中、本次失败排列，沿用安装/更新、依赖、BepInEx、批量和下载卡片。阻塞与失败卡支持复制公开摘要。Thunderstore 安装失败时，失败卡和仍可重试的安装或依赖卡都显示并复制本次具体错误。抽屉不随新任务自动打开。关闭游戏后解除游戏运行中造成的安装阻塞，应用仍需用户确认。
- **A13 (P0)** 批量更新：本地页只有可更新（`can_update`）的行带复选框，表头另有 Select updatable (N) / Clear selection 切换；选择按 `source_key` 保存，行刷新时清掉失效项。任务中心的批量卡片给出 Update selected (N) / Update all (M)，计数现算。点按钮后先逐项预检依赖（GitHub 源用 `remote_install_issues`，纯 Nexus 项用既有 prepare 路径），任一项 Missing / Outdated 就整批不开始，只弹一张聚合依赖卡列出全部阻塞；依赖解决后重新点击才开跑。干净的一批在 worker 里顺序执行：预检 → 应用前重查依赖 → 应用，卡片显示当前项 index/total；单项失败写日志并继续下一项，批量操作结束后保留一张失败摘要卡。单条更新行为不变。
- **A14 (P1)** QWERTY 键盘导航首版覆盖侧栏、本地模组和任务中心。方向键或 `j` / `k` 逐项移动，`g g` / `g e` 到首尾，`g h` / `g j` / `g l` 到侧栏、本地模组、任务中心。用 `F6` / `Shift+F6` 循环导航区。输入框继续交给原生输入法。菜单、抽屉和确认弹层关闭后恢复焦点，目标消失时回到相邻项或区入口。安装与删除沿用显式确认。

### O. 外观系统（像素风）

视觉基准是游戏内 UI 的像素硬边、方角与面板层级。默认主题 Copper 用中性深灰区分背景与面板，浅绿色标记操作和选中状态。窗口不显示游戏画面，也不做渐变、阴影或毛玻璃。

- **O1 (P0)** 内置 Copper、Console、One Dark、Tokyo Night，并可读取应用数据目录下的 `Theme.toml`。见[主题说明](../app/palette/overview.md)。下表是默认 Copper 色板。

| token | 值 | 用途 |
|---|---|---|
| `bg` | `#131415` | 窗口与页面底 |
| `surface` | `#222324` | 面板底 |
| `surface_raised` | `#303132` | 悬停行、输入框、控件底 |
| `border` | `#827C75` | 控件与区域分界 |
| `border_dim` | `#44423F` | 行分隔线、次要描边 |
| `text` | `#EEE8DE` | 正文 |
| `text_muted` | `#C0B9AF` | 作者、统计、次要说明 |
| `text_dim` | `#A29990` | 占位符、辅助说明 |
| `accent` | `#A0E4BC` | 已安装、可用、数值、启动按钮文字 |
| `accent_surface` | `#22372F` | 选中导航、启动按钮底、控件悬停底 |
| `accent_press` | `#345748` | 控件按下底 |
| `warn` | `#FFB980` | 有更新、警告、倒计时 |
| `danger` | `#F09893` | 错误、破坏性操作、禁用标记 |
| `link` | `#A2C9D3` | 外链、焦点框 |
| `request` | `#DCABD6` | 分享码请求 |

- **O2 (P0)** 语义映射由主题定义。各页面共享同一组配色角色。
- **O3 (P0)** 字体：内嵌「Fusion Pixel 12px」（OFL，含中英日字形），缺字形回落「Ark Pixel 12px」，再回落系统等宽；字号只有 12/24/36 三档（= 12px × 缩放）；1x 下正文行高 16px、列表行高 24px。禁用字体平滑与亚像素定位，文本基线必须落在整数像素。
- **O4 (P0)** 缩放：1x / 2x / 3x，默认 2x。所有尺寸按整数倍放大，1px 描边在 2x/3x 下为 2px/3px（保持 1 逻辑像素）；图标 16×16 逻辑像素，只做整数倍。
- **O5 (P0)** 面板规格：外框 1px `border`，向内让 2px 再画 1px 内框；标题嵌在上边框中央，左右各留 8px 断口（游戏里的「需求」「信息」「SAVE SLOTS」即此做法）；分节标题用 `warn` 或 `text`。
- **O6 (P0)** 控件规格：按钮单框 1px，1x 高 28px，hover 反色（底色 `text`、文字 `bg`），按下整体偏移 1px；输入框 1px `border_dim` + `surface_raised` 底，聚焦换 `link` 框；菜单与对话框同面板规格，无阴影。
- **O7 (P0)** 列表与表格：1x 行高 24px，行间 1px `border_dim`；hover 行底色 `surface_raised`；选中行文字 `accent`；列表头 `text_muted` 全大写拉丁或中文短词；滚动条 4px 滑块 `text_dim`，无箭头、无圆角。
- **O8 (P0)** 状态呈现：徽标与状态文本只用颜色 + 卡片左缘 2px 同色竖条，不铺大色块；禁用行整体 `danger`。
- **O9 (P1)** 图标：16×16 单色 1-bit 像素图集，运行时按 token 着色；不使用矢量图标与字体图标（上游 0.0.9-pre.2 引入的 material icons 不复刻）。
- **O10 (P1)** 动效：允许一次性入场（淡入/位移，≤450ms）、载入中指示（≤20Hz，只重绘指示本身）与低帧率脉冲（≤10Hz）；不做颜色补间，也不做手写阶梯/定时器补间；结构性布局变化只走 NSH 原生布局动画（`animate_layout`），目前仅侧栏折叠 176px ↔ 44px 一条，默认近临界 spring，`reduced motion` 下直接到终态。保留按下 1px 位移、hover 反色。Animated RGB、色相旋转、20FPS 全量重绘全部取消。
- **O11 (P1)** tooltip 规范（沿用上游语义）：纯文本标签不弹；只有按钮与被截断文本可 hover；空白 tooltip 抑制；批量／破坏性按钮必须写清作用范围。样式为黑底 1px 白框、最多两行。
- **O12 (P2)** 高对比模式：`bg #FFFFFF` / `text #000000` / `accent #007A33` / `warn #7A6A00` / `danger #B30000` / `link #005A7A`，其余 token 同步反转，供弱视与强光环境。
- **O13 (P2)** 不复刻：四色派生（`Mix`／`Shift`）、WCAG 运行时自动改色、色轮取色器、四个自定义预设槽、Animated RGB、10–20 字号滑块、圆角卡片与柔和阴影、白色 tooltip 底。

### P. 设置与迁移

设置页分组（每组一节，字段逐项复刻）：

- **P1 (P0) Folders**：Game folder（文本框 + Browse… + Detect）、Downloads folder（文本框 + Browse…）、Keep imported archives 开关（tooltip 说明“关=装完就移走”）。
- **P2 (P1) Appearance**：界面缩放三档（1x / 2x / 3x，默认 2x，改后即时生效）；主题选中后当前视图立即换色，并在下次启动时恢复选择。
- **P3 (P1) Nexus Mods**：key 输入 + Save / Clear + 说明“Premium 才能直连下载，可选”。
- **P4 (P1) Extras**：Enable easter eggs（“下次启动生效”）。
- **P5 (P1) Diagnostics**：说明文字、Copy report、Open logs folder。
- **P6 (P0)** 设置模型字段：gamePath、downloadPath、backupPath("Backups")、disableAutoDeleteImportedParentFiles、uiScale(2)、language("system"，跟随设备或 BCP 47 语言标签)、theme("copper")、highContrastMode(false)、protectedFilesPath("ProtectedFiles")、easterEggsEnabled、easterEggsPreferenceInitialized、localModsShareColumnCollapsed/Visible、dashboardListView、dashboardShowAdultMods、ignoredDependencyNames[]、homeOrder[]、setupCompleted(false，向导完成或跳过时置 true)。旧字段（textSize、四个颜色、activeUiPreset、animatedRgbEnabled、customUiPresets、themeColoursInitialized、rebrandThemeInitialized、缓存兼容性字段）读取时忽略、保存时丢弃。
- **P7 (P0)** 容错：JSON 解析失败不覆盖原文件，本次用默认值；数值越界夹紧（界面缩放 1–3、缩放档位非法则回落 2x）。
- **P8 (P1)** 写入用缩进 JSON，便于用户手改。
- **P9 (P1)** 设置页顶部固定「重新运行设置向导 / Run setup again / セットアップを再実行」按钮，始终可见；点击重开向导，不弹确认、不清已保存的设置，向导内每步仍即时保存。
