# 桌面应用

[联合安装任务卡](../../crates/app/src/app_state/tasks/joint_preview.rs)仅对新增或变化的版本冲突列出原要求与目标版本，显示风险并用「强制安装」替代普通确认。单项、多选或全部启用遇到新的直接冲突时，任务卡列出待启用项，点击「强制启用」才执行。关闭任务卡不改变档案。

运行入口为 `crates/app/src/lib.rs` 的 `App`，使用 `nsh.json` 声明的 Rust 模式。依赖版本以 [Cargo.toml](../../crates/app/Cargo.toml) 为准（当前 NSH 0.12）；CLI 使用对应版本。平台依赖关闭默认特性并显式启用 `webp`（Linux／Windows 封面解码）与 `shader`（WGSL 字符雨与棋盘格遮罩）。页面、共享控件、导航和任务状态分别从这些入口查找：

| 任务 | 源码 |
| --- | --- |
| 新页面、导航与键盘操作 | [导航表](../../crates/app/src/shell/nav.rs)、[页面入口](../../crates/app/src/pages.rs)、[外壳约定](shell/overview.md) |
| UI 布局、动效和主题 | [设计记录](../../DESIGN.md)、[共享组件](../../crates/app/src/components.rs)、[调色板](palette/overview.md) |
| 页面共享状态与后台工作 | [Ui](../../crates/app/src/app_state/state.rs)、[app_state 模块表](../../crates/app/src/app_state.rs) |
| GitHub 备用线路与 Gist 云备份 | [服务与凭据](../../crates/app/src/pages/settings/services.rs)提供 GH-Proxy 开关与 GitHub OAuth Device Flow 登录，[github.rs](../../crates/app/src/app_state/github.rs)管理登录、Secret Gist 备份/恢复/删除与设置刷新。 |
| 设置向导 | [欢迎页和进度条](../../crates/app/src/setup/navigation.rs)与[步骤切换](../../crates/app/src/setup.rs)共用当前步骤。欢迎页独立显示，后续六步的内容可滚动，底部保留导航。 |
| 设置向导的档案步骤 | [档案初始化](../../crates/app/src/setup/profile.rs)显示活动档案或预览新空档案，确认后创建并启用，成功后刷新档案与模组。已保存档案的切换留在模组档案页。 |
| 安装确认、批量队列与任务卡 | [安装状态](../../crates/app/src/app_state/install.rs)、[任务卡数据](../../crates/app/src/app_state/tasks.rs)、[批量队列与任务日志](../../crates/app/src/app_state/task_logs.rs)、[原地确认单](../../crates/app/src/shell/pacman_modal.rs)、[部署语义](../core/profiles/overview.md#部署与提交) |
| 模组浏览、CUR 与详情 | [平台目录页](../../crates/app/src/pages/mod_browser.rs)、[CUR 页面约定](pages/remote/overview.md)、[Nexus 详情](../../crates/app/src/pages/mod_browser/nexus/detail.rs) |
| 关于与回声洞 | [关于页面约定](pages/about/overview.md) |
| 联机与桥控制 | [桥轮询](../../crates/app/src/app_state/bridge.rs)、[联机控制](../../crates/app/src/app_state/multiplayer_bridge.rs)、[协议](../bridge/protocol.md) |

新增页面从导航表、页面入口和文案接入。筛选、选择和输入草稿默认由页面持有；只有跨页共享或必须跨页继续执行的状态才进入 app 层。[模组浏览](pages/mod_browser/overview.md)共用搜索、分页、封面和布局，Nexus 与 Thunderstore 各自管理平台筛选与操作。[工具栏](../../crates/app/src/pages/mod_browser/toolbar.rs)将排序和视图放在同一菜单，安装状态可直接筛选。[浏览反馈](../../crates/app/src/pages/mod_browser/feedback.rs)显示目录和文档错误摘要，原始错误按需展开。清空无匹配条件时重置共享搜索词与当前平台的安装状态筛选，保留排序、视图和另一平台的筛选。[共享布局](../../crates/app/src/pages/mod_browser/layout.rs)复用外壳的 FocusList 按条目标识移动焦点和滚动。宽窗打开详情时临时改用紧凑列表，返回后恢复原视图并定位所选项；原项离开结果时聚焦结果区。

页面展示 signal 数据。耗时操作放进 `blocking`，由 app 级 `spawn_worker` 持有任务，避免触发控件被替换时取消工作。Nexus 详情从目录行读取依赖标签，Bridge 轮询在释放共享 `Hub` 锁后等待游戏回包。安装任务卡的预览和取消时使用的暂存目录均来自待确认的 `PackagePlan`。涉及确认范围的执行由 core 复核。远程任务用 `RemoteWork` 区分占用原因；任务中心只在联合应用时展示对应取消动作。启动游戏及目录封面队列在 worker 内获取 Hub 锁，UI 不等待这两个操作。

清理卡分开展示未引用 Store 版本和历史运行副本，确认前标明保留范围与逻辑大小。单项和批量启停由原有后台任务调用 Hub，成功后在同一任务中读取一次已安装列表，UI 用该结果刷新本地、远程和 Bridge 状态。单项启停不请求会被丢弃的单行扫描结果。

[依赖冲突报告](../../crates/app/src/app_state/reports/conflict.rs)按已解析的 CUR 依赖展示包 ID 和版本范围。已安装模组的 Cuprum 或 Bridge 协议要求不满足时，任务卡显示当前匹配版本，提供「查看已安装模组」入口，省去对宿主约束无效的 Thunderstore 换版和刷新操作。普通名称与诊断字段仍按原规则过滤。

文案按语言放在 [英语](../../locales/en.yml)、[简体中文](../../locales/zh-CN.yml) 和 [日语](../../locales/ja.yml) 文件。各语言使用相同的文案键和命名占位符。启动时按已选语言初始化提示和目录占位文案。手动切换或恢复跟随系统后，等 NSH 应用语言再刷新提示和缓存的文案。

界面指引沿用导航和按钮的实际名称。已安装页从当前档案移除模组用「移除 / Remove / 除外」，删除档案用「删除 / Delete / 削除」。CUR 与 Thunderstore 普通变更共用「应用变更 / Apply changes / 変更を適用」，强制操作与回滚保留专用确认文案。

新增语言时在 `locales/` 下以语言标签命名 YAML 文件，并更新[设置页的语言列表](../../crates/app/src/i18n.rs)。开发、测试和打包入口见[验证指南](../TEST-PLAN.md)。

[Thunderstore 结果](../../crates/app/src/pages/mod_browser/thunderstore.rs)默认横向信息卡片，可在本页切换大图网格和紧凑列表，独立计算网格列宽和上限，使用 1:1 图位完整展示包图标，简介最多两行；与 Nexus 只共用图片加载与占位渲染，不共用封面比例。[封面队列](../../crates/app/src/app_state/covers.rs)启动时仅从磁盘预读两个目录各自首页的已有封面，按默认顺序预取前几张本地图片。浏览时先一次性发布当前页的磁盘命中，再以最多四个并发请求补齐缺图。目录刷新不阻塞已缓存图片，切页后按最新列表补齐，缺图不改变卡片尺寸；刷新或重新进入结果可重试失败图片，同一轮最多尝试一次。窄窗详情复用目录缓存，Thunderstore 在标题区右侧等比展示包图标，Nexus 将封面移到标题区右侧作为渐隐背景，正文不重复展示。标题卡宽度不足 285 个逻辑像素或图片不可用时，Nexus 用纯色背景，文字可用整行。宽窗仍在正文中显示 Nexus 封面。空间不足时工具栏和分页随结果滚动，详情仅固定返回按钮，标题和正文共用一个滚动区。Thunderstore 的说明和更新日志在打开对应标签后读取，依赖来自所选版本的目录记录。更新筛选只比较同源已装版本与目录首版，沿用详情的版本比较规则。[文档状态](../../crates/app/src/app_state/thunderstore_docs.rs)按来源、包、精确版本和文档类型保存结果，只并发执行一份文档请求；失败可重试。模组的安装状态仍来自现有模组扫描和活动档案，成功应用后同一份刷新结果供浏览、CUR 和已安装页使用。

模组档案页的「部署回滚」在任务中心列出同档案下安装组合不同的快照，按新到旧浏览。只改启停不产生候选。预览用当前名称与历史条目比较，确认时重新核对当前档案与所选快照。升级预览和回滚选择共用任务卡，换任务时清除旧选择。

整合包导出预览会列出留在本机的迁移资源目录，计数只包含可导出的模组。校验受阻、模组列表不完整时隐藏计数。

整合包页按当前界面语言显示 Thunderstore 包名、版本及依赖差异。导出时无法核实精确版本会提示先到模组浏览页刷新目录，声明冲突时提示核对档案。导入时声明不符会提示向提供者索取重新导出的包。整合包计划错误直接显示具体原因，不套用更新安装失败的提示。

[档案页整合包](../../crates/app/src/pages/cupkg.rs)从指定档案导出 `.cupkg`，也可打开本地整合包或单独选择本地 CUR 元包索引中的版本，不改变普通 CUR 包安装。[后台任务](../../crates/app/src/app_state/cupkg.rs)经 Hub 生成预览，列出来源、精确版本、启停、依赖、内嵌状态、待下载项、可能访问的 HTTPS 主机和阻塞原因。只有确认后才下载；可请求取消，结束当前不可中断的操作后清理暂存，不撤销已完成的切换。手动模组默认不内嵌；只允许逐项确认有再分发权的本地条目，变更后重新预览。导入前提示可执行代码风险，留空沿用原名，只创建并切换到新档案。有阻塞项或规划失败时不能确认；仅将已预览的计划交给 Hub 执行，失败需重新预览。成功后刷新档案，导入还刷新模组。

[游戏翻译](../../crates/app/src/pages/localization.rs)独立于应用界面语言。页面经后台任务扫描正式版安装，按非官方受管译本与官方／内置只读译本分节展示，并提供概览统计、搜索筛选、覆盖率分段仪表及官方区折叠控制；只有匹配归属记录的第三方译本可更新或移除。预览以确认卡显示完整目标路径、共享范围及本机 EN 对照。整合包导出单列译本授权，导入成功后转到「游戏翻译」页供逐项安装或跳过。见[安装和恢复](../core/hub/localization.md)。

仅可编辑的 v2 条目提供启停和移除。移除仅支持单项和多选。已移除删除全部的入口。确认时列出条目及目标路径。

已安装页由 pages/local.rs 管理独立滚动区。按部署路径选择，更新资格独立计算。筛选或刷新时只保留可见的有效选择，批量操作固定在列表上方。右侧状态仪表、模组详情均可单独收纳，窄窗改为紧凑布局。
