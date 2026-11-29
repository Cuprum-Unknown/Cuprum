> 已归档 · 2026-11-29。本文保留原有记录。现行入口见[路线图](../ROADMAP.md)。

# Casualties Hub 功能清单（Rust + nsh 重写用）

上游参照：`Casualties-Hub/Casualties-Hub-Public-Releases`（C# / .NET 10 / Avalonia 11），源码快照 0.0.8-pre.6.1，公开版本 0.0.9-pre.2。
本文只做**功能盘点**：把现有应用拆成可独立实现、可验收的条目，并标注优先级与 Rust/nsh 侧的落点。
标记：**P0** 核心可用（没有它产品不成立）／**P1** 完整度（正式版应有）／**P2** 打磨与彩蛋／**⚠** 需要先用 nsh 做能力验证。

---

## 0. 产品定位

Casualties Unknown（Nexus 游戏域 `scavprototype`）的 BepInEx 模组管理器 + 启动器，单机桌面应用：

- 浏览 Nexus 社区模组目录（元数据来自社区维护的 nexusmods.json，不是抓 Nexus 网页）；
- 把下载好的压缩包装进 `BepInEx/Plugins`，管理启用/禁用/删除/更新提示；
- 保护用户自己改过的皮肤与资源，重装后可还原；
- 用分享码交换 modlist；
- 预览 CustomSprites 皮肤（按游戏内骨骼摆位合成）；
- 通过 Steam 启动游戏（Proton 下必须走 steam:// 否则 BepInEx 不加载）；
- 公告、发布说明、诊断日志、像素风界面。

**硬性约束（必须继承，属产品规则而非技术细节）**

1. 不绕过 Nexus 的认证 / Premium / 下载页 / 速率限制 / 广告；不抓取 Nexus；不伪造或复用抓包得到的下载链接；不冒充 Vortex；不重托管模组文件。
2. 普通用户（无 Premium key）一律回到原始 Nexus 页面；只有用户自己的 Premium key 才走官方 API 直连下载。
3. Nexus key 不进日志、不进远端请求、不提交仓库；只存本机。
4. 全部远端响应视为不可信输入（描述、公告、链接、元数据）；链接只允许 http/https/steam。
5. 不做遥测：不建安装 ID、不上报活跃度（0.0.8 起已移除 Supabase 与匿名 UUID）。
6. 用户数据（设置、日志、备份、受保护资源、下载、凭据）全部放在仓库之外的应用数据目录。
7. 破坏性操作（删全部模组、覆盖文件、还原备份）必须显式确认，并写清作用范围。

---

## 1. 功能域总览

| 域 | 内容 | 优先级 |
|---|---|---|
| A 应用外壳 | 侧栏导航、标题栏、状态栏、窗口、字体缩放、开发者控制台入口、彩蛋 | P0/P1 |
| B 游戏目录识别 | 手动选择、自动检测（Steam 库扫描）、三种路径粒度 | P0 |
| C Nexus Dashboard | 社区目录列表、搜索/过滤/排序、18+、双视图、详情、右键菜单、下载入口 | P0 |
| D 下载收件箱 | 目录监视、下载完成判定、自动导入询问、归档移动 | P0 |
| E 本地模组管理 | 扫描、版本读取、更新判定、启用/禁用、删除、批量 | P0 |
| F 压缩包安装 | 分类、安装计划、覆盖警告、皮肤槽位、依赖提示 | P0 |
| G 依赖/兼容/已知 bug | 目录数据、缺失依赖、冲突、已知 bug、忽略 | P1 |
| H 分享码 | 生成、导入、缺失项处理 | P1 |
| I 受保护资源 | 保护文件/文件夹、全部还原、移除 | P1 |
| J 备份 | 创建、还原、删除、打开 | P1 |
| K 皮肤预览 | 槽位发现、骨骼合成、头部/表情、镜像、缩放平移、缺失提示 | P1 |
| L Hub Home | 公告、历史公告、What Changed、发布信息、外链、Credits | P1 |
| M Nexus 凭据与直连下载 | key 保存/加密、files.json 选文件、download_link、落盘 | P1 |
| N Steam 启动 | app id 解析、steam:// 启动、回退 | P0 |
| O 外观系统 | 像素风主题、1px 双框、像素字体、整数缩放、语义状态色 | P1 |
| P 设置与迁移 | 全部设置项、旧配置迁移、JSON 容错 | P0 |
| Q 日志/诊断/崩溃报告 | 会话日志、保留策略、崩溃报告、诊断命令、自检命令 | P0 |
| R 多人页（虚拟局域网） | EasyTier 隧道、C1 房间码、房主发现、连接状态与对端表 | P1 |
| S 打包发布 | 单文件、内嵌资源、Data 覆盖、双平台、版本注入 | P0 |
| T 已移除功能 | 自更新、应用内卸载器、HubContent 订阅源、Supabase | 不复刻 |
| U 来源表与整合包 | 来源优先级、GitHub 内置 tag、用户正则、表校验、CUPK1 整合包 | P2 |
| V GitHub 清单与源管理 | 清单 schema 编辑器、Settings 里的源开关与缓存管理 | P2 |
| W 游戏内联动（Bridge） | 桥发现与握手、连接状态、联机/存档/皮肤三个 mod 的只读状态与受限命令 | P0/P1 |
| X BepInEx 自动安装 | 5 LTS / 6 Mono 选择、sha256 校验、两段式安装、修复重装、IL2CPP 与运行中拒绝 | P0 |
| Y 远程模组页 | 本机 GitHub 清单的只读浏览、搜索/过滤/分页、首次安装与按清单更新 | P1 |
| Z 内容库与档案 | 配置档案的列表/新建/应用/删除，内容库迁移的扫描与执行 | P1 |

---

## 2. 逐项功能

### A. 应用外壳与导航

- **A1 (P0)** 左侧栏由 `shell/nav.rs` 的 `NAV` 表驱动：Hub Home（默认页）、模组组（Nexus Dashboard / Remote Mods / Local Mods / 模组档案，父节点只折叠/展开、不切页）、Multiplayer、Skins & Backups、Settings、About；折叠状态只在本次运行内保留（不落盘）。折叠/展开是一次 NSH 原生布局动画（`animate_layout` + `LayoutTransition::spring`）：宽度在 176px 与 44px 之间插值，响应 220ms、阻尼比 0.8，快速连点从当前帧重新收敛，不再用定时器阶梯跳变。页面身份是稳定 id，不依赖索引；子页的页头与状态栏显示「模组 / <子页>」两段路径。Credits 不进侧栏，由 Hub Home 打开。每次切页重建页面实例（读最新设置，等价于“切页即刷新”）。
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
- **A12 (P0)** 任务中心：右侧窄入口悬停或键盘聚焦时展开，激活后打开独立滚动的侧抽屉。按需处理、进行中、本次失败排列，沿用安装/更新、依赖、BepInEx、批量和下载卡片。阻塞与失败卡支持复制公开摘要。Thunderstore 安装失败时，失败卡和仍可重试的安装或依赖卡都显示并复制本次具体错误。抽屉不随新任务自动打开。关闭游戏后解除游戏运行中造成的安装阻塞，应用仍需用户确认。
- **A13 (P0)** 批量更新：本地页只有可更新（`can_update`）的行带复选框，表头另有 Select updatable (N) / Clear selection 切换；选择按 `source_key` 保存，行刷新时清掉失效项。任务中心的批量卡片给出 Update selected (N) / Update all (M)，计数现算。点按钮后先逐项预检依赖（GitHub 源用 `remote_install_issues`，纯 Nexus 项用既有 prepare 路径），任一项 Missing / Outdated 就整批不开始，只弹一张聚合依赖卡列出全部阻塞；依赖解决后重新点击才开跑。干净的一批在 worker 里顺序执行：预检 → 应用前重查依赖 → 应用，卡片显示当前项 index/total；单项失败写日志并继续下一项，批量操作结束后保留一张失败摘要卡。单条更新行为不变。
- **A14 (P1)** QWERTY 键盘导航首版覆盖侧栏、本地模组和任务中心。方向键或 `j` / `k` 逐项移动，`g g` / `g e` 到首尾，`g h` / `g j` / `g l` 到侧栏、本地模组、任务中心。用 `F6` / `Shift+F6` 循环导航区。输入框继续交给原生输入法。菜单、抽屉和确认弹层关闭后恢复焦点，目标消失时回到相邻项或区入口。安装与删除沿用显式确认。

### B. 游戏目录识别

- **B1 (P0)** 设置里可选三种粒度：游戏根 / `BepInEx` / `BepInEx/Plugins`；内部统一解析出 Plugins 与应用根（Proton 常建小写 `plugins`，必须逐段大小写不敏感解析，但返回真实大小写路径）。
- **B2 (P0)** 自动检测：Steam 库清单 → `steamapps/common/*` 中含 “Casualties” 的目录；超时/失败返回空（不阻塞启动）。
- **B3 (P1)** 检测对话框：说明“不知道游戏在哪就无法判断已安装什么”，提供 Detect automatically / Choose folder… / Open Settings；检测成功回写设置并提示。
- **B4 (P1)** 路径安全：所有拼接都走“解析真实子项 + is_inside 校验”；比较规则 Windows 大小写不敏感、Linux 敏感（否则 Linux 上会把不同文件当同一个，涉及删除时是数据事故）。
- **B5 (P1)** 下载目录默认值：读 XDG `user-dirs.dirs` 的 `XDG_DOWNLOAD_DIR`，成功解析且存在才用，否则 `~/Downloads`。

### C. Nexus Dashboard

- **C1 (P0)** 数据源：社区元数据 `nexusmods.json`（GitHub raw），整个列表一次取回，本地分页 50 条/页；页面底部 “Page X of Y · N mods”。
- **C2 (P0)** 缓存策略：成功列表缓存 6 小时（成人标记会变，所以不能久）；请求带 `If-None-Match`/`If-Modified-Since`，304 复用缓存；网络失败退回离线缓存；两者皆无时显示错误态但不阻塞本地模组管理。
- **C3 (P0)** 搜索：匹配 名称 / 作者 / 描述（描述先做 BBCode 去标记再匹配）。
- **C4 (P0)** 过滤下拉：All mods / Installed / Not installed / Updates available。
- **C5 (P0)** 排序下拉：Most downloaded / Most endorsed / Name A-Z / Author A-Z。
- **C6 (P0)** 18+ 复选：默认关；关时不显示 `ContainsAdultContent`；tooltip 说明。
- **C7 (P0)** 双视图：tiles（封面 + 底部名称/作者/下载数）与 list（小缩略图 + 名称 + 作者 + 单行摘要 + 下载数 + 认可数）；切换按钮为分段控件，选择跨启动记忆。
- **C8 (P0)** 详情：点 tile → 网格上浮层（完整描述、图、统计、动作、依赖行），X / 再点同 tile / 点外部关闭，网格保持滚动位置；list 视图点行 → 行下展开描述与大图。
- **C9 (P0)** 右键菜单：模组动作（Download/Open Download/Update/…）、显示/隐藏详情、View mod page on Nexus、Copy Nexus link。
- **C10 (P0)** 状态徽标：Installed / Update available / Disabled，用文字色区分（accent / warn / danger）+ 卡片左缘 2px 同色竖条，不铺底色。
- **C11 (P0)** 封面图：异步抓取 + 磁盘缓存（按 URL 的 SHA-256 截断命名），并发上限 4，失败记一次本会话不再重试，只允许 http/https，解码在工作线程，缺失时显示 “No image”。
- **C12 (P1)** 描述渲染：去 BBCode（`[url=]…[/url]` 留文字、`[br]`/`<br>` 归一为换行、其余标签剥除、HTML 实体解码、3 行以上空行压成 1 行）；仅在作者留空行处出现段间距（单倍行距）。
- **C13 (P1)** 动作语义：无 Premium key → “Open Download” 打开 Nexus Files 页（`?tab=files`）；有 key → “Download” 走直连；本地副本过期 → “Open Update”；本地已禁用 → “Re-enable in Local Mods”；模组被来源表指到 GitHub／自定义页时，按 U 的规则换成 “Open release” / “Open source page”（见 U1）。
- **C14 (P1)** 外链按钮（↗）：打开普通模组页；复制链接进剪贴板。
- **C15 (P1)** 依赖行：来自依赖目录，“Requires: …”，无数据时 “No known dependencies”。
- **C16 (P1)** 无游戏目录态：整页替换为空态卡片（No game folder set + 三个按钮）。
- **C17 (P2)** 统计展示：下载数、唯一下载数、认可数（含 hover tooltip 全量数字），紧凑格式。
- **C18 (P2)** 描述为空的兜底文案：“No description was supplied by the mod author.”。
- **C19 (P1)** 刷新按钮：强制重取目录（忽略缓存），期间置 loading 态。

当前实现采用自适应像素网格与紧凑列表，网格详情打开侧抽屉，列表详情在行内展开。描述支持有限的 BBCode/HTML 格式，由 NSH 原生渲染，正文中的外链及图片不作为交互资源加载。封面只请求 Nexus 静态 CDN 的 HTTPS 模组资源。现有官方 API 下载与浏览器下载页两条路径保留。

> 上游还有一个 Nexus GraphQL “popular mods” 客户端（`NexusService`，POST `api.nexusmods.com/v2/graphql`，取前 50），当前 Dashboard 实际走社区目录。重写建议：只在需要官方数据时保留，默认不实现。

### D. 下载收件箱与自动导入

- **D1 (P0)** 监视下载目录（可配置）中的 `.zip/.7z/.rar`；监听 Created + Renamed（浏览器先写 `.part` 再改名），忽略 `.part/.crdownload/.download/.tmp/.partial/.opdownload` 与 dotfile；同一路径只处理一次（并发字典去重）。
- **D2 (P0)** 完成判定双策略：Windows = 能以独占方式打开且长度 > 0（2s 间隔，最多 30 次）；Linux = 大小连续 3 次不变（1s 间隔，最多 60 次，注意 Linux 的锁是 advisory，独占打开会在下载中成功）。超时/文件消失 → 记日志放弃，不弹窗。
- **D3 (P0)** 判定完成且已配置 Plugins 时，弹询问对话框（Yes/No）；No 不动文件，Yes 进入安装流程。
- **D4 (P0)** 安装前先 InspectArchive 出计划，再按计划安装；安装成功事件驱动本地模组页刷新。
- **D5 (P0)** 装完默认把原压缩包移出收件箱到 `<appdata>/ImportedDownloads/yyyy-MM-dd_HH-mm-ss_<name>`，避免反复导入；设置“Keep imported archives in the downloads folder”为真则原地保留。
- **D6 (P1)** 移动失败不影响“安装已成功”的结论，只记日志。
- **D7 (P1)** 未配置 Plugins 时不询问，只记日志。
- **D8 (P1)** 监视器启动失败给出可操作提示（Linux 提示 `fs.inotify.max_user_watches`）。
- **D9 (P1)** 皮肤包：完成判定后先问目标槽位（st0–st9 显示占用情况），选定后安装。
- **D10 (P2)** 用户关闭对话框/取消 → 归档留在原地，不再自动重试。

### E. 本地模组管理

- **E1 (P0)** 扫描 `Plugins` 下一级：目录型模组、`.dll`，以及禁用态 `.dll.disabled`；按名称排序。
- **E2 (P0)** 每项信息：名称、安装版本、期望版本、Assembly 版本、BepInEx 插件版本、文件修改时间、GUID、Nexus URL、DLL 路径列表、来源路径、是否禁用、是否过期、缺失依赖、冲突、已知 bug、是否被分享码请求。
- **E3 (P0)** 版本证据展示：“Assembly x | BepInEx y | Modified t”，没有证据时 “No version evidence found”。
- **E4 (P0)** 更新判定（与元数据比对）：0.0.0.0 视为占位符不算过期；只要任一新于元数据即 “up to date”；文件修改时间 ≥ 元数据 `LatestFileModifiedUtc` 也算 up to date；全部新于全部期望值才算 out of date。被禁用的模组不报更新。
- **E5 (P0)** 状态文案（逐字复刻）：Disabled — re-enable… / placeholder 提示 / Up to date: X 1.2 matches Y 1.2 / installed newer than live metadata / modified date matches / No comparable update data was found. / Out of date: 1.0 is below 1.3。
- **E6 (P0)** 禁用/启用：散装条目把该模组所有 DLL 在 `.dll` 与 `.dll.disabled` 间改名，目标已存在则报错 “Cannot rename 'X' because 'Y' already exists.”；活动档案条目只部署或解部署目标，更新 `enabled` 及相关依赖状态。档案条目详情标注「档案内」。
- **E7 (P0)** 禁用态视觉：显示「已禁用」，降低名称强调，动作按钮显示 Enable。
- **E8 (P0)** 批量：Disable all / Enable all（递归匹配两种扩展名；活动档案条目同步改 `enabled` 并应用）；Delete all（删空 Plugins，破坏性确认，tooltip 写明不动受保护资源与设置；同时清空活动档案条目，Store 副本保留）。
- **E9 (P0)** 单项删除：散装条目按来源路径删除（目录或文件）；活动档案条目从档案移除并重新应用（解链，Store 副本保留）。
- **E10 (P0)** 三列布局：每列可从 8 种视图任选 —— Enabled Mods / Disabled Mods / Sharecode Requested Mods / Missing Dependencies / Update Available / Incompatibility / Known Bugs / Needs Attention；默认 启用 / 禁用 / 分享码请求。
- **E11 (P1)** 第三列（分享码）可手动隐藏/显示（开关持久化）；隐藏时网格第三列宽度归零。
- **E12 (P1)** 本地搜索框：匹配名称、GUID、依赖标签。
- **E13 (P1)** 「导入模组」单选本地 ZIP、7z、RAR 或 DLL，任务中心显示版本、目标与警告。确认后入库并部署到活动档案，必要时沿用 `Default` 回退。已安装或目标冲突时拒绝，取消只清理临时副本。Refresh 重扫并重新比对元数据。
- **E14 (P1)** 行内动作按上下文出现：Toggle（Enable/Disable）、DependencyActionLabel（Download / Open Download）、Ignore（依赖）、Out of date（打开 Nexus Files 页或来源页）、ShareCodeActionLabel（Open Download / Search Nexus）、Ignore（分享码）、Delete；来源为 GitHub 时“Out of date”打开 release 页。
- **E15 (P1)** 未匹配元数据的模组：名称用文件名去扩展，版本取第一个未禁用 DLL，“Not listed in the community catalogue, so update status is not checked.”。
- **E16 (P2)** 版本证据缺失、GUID 缺失的模组仍要能显示与操作，不能因缺数据整页失败。
- **E17 (P1)** 匹配算法：DLL 名与元数据 `DllNames` 先去掉 `.dll`/`.dll.disabled` 后缀，再忽略大小写求交；优先“归一化名 == DLL 茎名”，其次 `DllNames` 只有一项的，最后按 `DllNames` 数量升序（避免同名不同模组串台，例如自带 CUCoreLib.dll 的模组）。活动档案条目带 `github:` source 时，先用清单显示名匹配元数据，并要求该元数据仍包含条目的 `match.dll`，避免整包被更小的候选抢走。

实现状态（2026-11-19）：core 已落地 E1 扫描、E2 的主要字段、E3 版本证据、E4 更新判定、E5 状态文案、E6 禁用/启用（含活动档案条目）、E8 的批量禁用/启用与 Delete all（含活动档案条目）、E9 单项删除、E15 未收录模组、E17 匹配；E6、E7、E8、E9 的界面已接，档案条目在详情显示「档案内」，可启停/删除；分享码请求、已知 bug 数据、E10–E14 的界面仍未做。

本地模组页已有 Refresh 和 E13 的手选文件入口。确认安装后刷新本地模组、远程目录安装状态与档案列表；下载收件箱（D）未接入这条流程。

### F. 压缩包安装（安装计划）

- **F1 (P0)** 支持 zip/7z/rar；解到临时 staging，生成计划后删除 staging。
- **F2 (P0)** 分类：含 `BepInEx`/`Plugins` 目录 → BepInExLayout（保留布局，装到游戏根或 Plugins 父级）；只含 DLL → PluginDll（装到 Plugins 根）；含 `experimentCrus.png` → CustomSprite；其余 → Unsupported（拒绝并说明）。
- **F3 (P0)** 覆盖检查：列出将被覆盖的目标文件（含目标已有 `.dll.disabled` 的情形），安装前警告。
- **F4 (P0)** 安装时复制除 `.txt` 之外的全部文件。
- **F5 (P0)** CustomSprite：槽位目录必须是 `^st\\d+$`；找到 `experimentCrus.png` 后向上取最近的含 `Head/` 或 `Body/` 的父目录为源根，**不压平**目录结构；目标是 `CustomSprites/stN`，先删后拷。
- **F6 (P1)** 依赖提示：把压缩包 DLL 名与元数据 `DllNames` 求交得到模组名，查依赖目录；“Known required library/libraries: … 安装前请自行安装，本版不自动下载依赖”。无目录条目则提示“依赖未经验证，需人工确认”。
- **F7 (P1)** 多人模组识别：文件名含 Krokosha/CasualtiesMP/Multiplayer 时警告“需按专用说明安装，将解到游戏根而非 Plugins”。
- **F8 (P1)** 皮肤槽位对话框：显示每个槽位已占用的精灵数量；空槽安装不再提示覆盖。
- **F9 (P0)** 路径安全：拒绝绝对路径、`..`、盘符、符号链接穿越；任何写入目标必须 `is_inside(Plugins|游戏根|CustomSprites)`。
- **F10 (P1)** 安装完成后通知本地模组列表刷新（缓存失效）。
- **F11 (P1)** 安装失败要区分“解包失败 / 计划不支持 / 写盘失败”，并保持 Plugins 不被半成品污染（先 staging 校验，再落盘）。
- **F12 (P1)** 包内重复插件：安装或更新时，包内 DLL 若与已安装的另一个模组 GUID 相同、且目标不是该模组自身目录，跳过该 DLL 并在计划警告里说明，避免整包自带的 CUCoreLib 与独立安装重复。

实现状态（2026-11-19）：`install` 模块已实现 zip/7z/rar staging、BepInEx/plugins 与 Mod 布局、归属冲突、备份/替换/回滚；Hub 的 `prepare_package_update` / `apply_package` 已接 Store、活动档案与 Links，并在计划阶段跳过包内与已装模组同 GUID 的 DLL（F12）。

### G. 依赖 / 兼容 / 已知 bug 数据

- **G1 (P1)** 内嵌依赖目录 JSON：`{dependencies:[{mod, requires:[{name, guid?, minimumVersion, note, optional?}]}]}`；键名归一化（只留字母数字、小写）匹配，guid 命中优先于 name 命中，name/guid 至少一个非空。
- **G2 (P1)** 内嵌不兼容目录 JSON：`{incompatibilities:[{modA, modB, note}]}`，双向匹配。
- **G3 (P1)** 缺失依赖：只对启用中的模组计算；列在行内 “Missing: … Please install before launching.”；提供 Download / Open Download / Ignore（Ignore 持久化到设置）。行内标注只看已装模组；安装前门禁见 G7。
- **G4 (P1)** 冲突：“Incompatible with mod X”；已知 bug：“Known bug: …”。
- **G5 (P1)** 数据文件覆盖顺序：可执行文件旁 `Data/Catalogs/` > 内嵌资源 > 旧路径；按“文件变了才重载”缓存。
- **G6 (P2)** 社区兼容性规则解析器（`type|modA|modB|severity|message`，type ∈ conflict/bug/manual）：上游设置里仍保留缓存字段，但订阅源在 0.0.9 已移除。**建议不复刻**，除非要兼容旧配置。
- **G7 (P0)** 安装前依赖门禁：首次安装合并清单条目 `depends`、依赖目录与 staging DLL 的 `BepInDependency`；更新合并依赖目录与 staging DLL。optional 跳过，缺依赖或版本低于 `minimumVersion` 时阻断，不下载（staging 复查失败则清 staging）。staging 复查时，包内自带的 DLL 按文件名或插件 GUID 视为已提供。已知缺失项给一键安装，未知项给 Nexus 搜索，过旧项要求手动更新；自动安装只对清单里明确列出的缺失项，且必须由用户点按钮确认。

### H. Modlist 分享码

- **H1 (P1)** 生成：取未禁用且有 GUID 的模组，按 GUID 去重、按名排序，输出 `CUH1:` + 逗号分隔的 `GUID~metadataId@version`（URI 转义）；复制进剪贴板并提示。
- **H2 (P1)** 导入：校验前缀（“That is not a Casualties Hub modlist code. It must begin with CUH1:.”）；兼容旧格式 `GUID@version` 与四段式；结果落 `<appdata>/ImportedModlist.json`。
- **H3 (P1)** 只识别缺失项，不静默下载：缺失项在本地模组页以紫色呈现，动作 “Open Download”（有精确 Files 页标识）或 “Search Nexus”（无标识），可 Ignore。
- **H4 (P1)** 去重匹配规则：导入项与已安装项在 GUID / metadataId / 名称任一相等时视为同一项（避免误报缺失）。
- **H5 (P2)** 分享码按钮与粘贴框放在 Local Mods 顶栏；tooltip 说明“只是清单，不下载任何东西”。

### I. 受保护资源

- **I1 (P1)** Protect files… / Protect folder…：只能选 Plugins 内的项；目录整拷、文件拷贝到 `<appdata>/<ProtectedFilesPath>/<相对路径>`；同相对路径去重；清单存 `ProtectedFiles.json`。
- **I2 (P1)** Restore all：按相对路径深度升序，先删目标当前版本再从备份拷回；返回还原条数并提示。
- **I3 (P1)** Remove：只删备份与清单项，绝不动游戏内文件；校验备份路径在保护根内。
- **I4 (P1)** 列表项显示 DisplayLabel（文件/文件夹 + 相对路径）与 SavedPath；Open folder 打开备份根。
- **I5 (P2)** 空态说明：解释“保护的是你自己改过的皮肤等，重装或更新不会丢”。
- **I6 (P1)** 越界错误提示：“Choose files or folders inside the resolved Plugins folder.” / “The protected item has an invalid saved path.”。

### J. 备份

「皮肤与备份」页面暂不在侧栏显示。

- **J1 (P1)** Back up now：把 Plugins 全部内容复制到 `<backupRoot>/yyyy-MM-dd_HH-mm-ss`（绝对路径配置则用之，否则 appdata/Backups），不动原文件，提示“有备份总是安全的”。
- **J2 (P1)** 列表：标题（时间戳）、摘要（文件/目录数）、路径；动作 Open / Restore / Delete。
- **J3 (P1)** Restore：覆盖式拷回（同名覆盖，备份中不存在的新文件保留）；需要确认。
- **J4 (P2)** Delete：只删备份目录，需要确认。
- **J5 (P2)** 空态与刷新。

### K. Skins & Backups（皮肤预览）

- **K1 (P1)** 页面合并三个标签：Skin Preview / Protected Assets / Backups。
- **K2 (P1)** 槽位发现：`Plugins/CustomSprites/st\d+`，只保留精灵数 > 0 的槽位；Head/Body 各自统计 PNG 数（大小写不敏感）；按数字排序（st10 不能排在 st1 与 st2 之间）。
- **K3 (P1)** 列表项：`ST0`、`3 head · 12 body`；缺必需精灵时红色并 hover 列出缺失文件名。
- **K4 (P1)** 合成：按游戏内 17 个 SpriteRenderer 节点的局部变换（Head/Eyes/UpTorso/DownTorso/Tail/双臂/双手/双腿/双脚，含 Eyes 依附 Head、Tail 依附 DownTorso 的父链合成），8 px = 1 Unity unit；先量出旋转后的真实包围盒做画布，再按 SortingOrder 叠放；像素插值必须关（否则糊成一片）；尺寸取像素尺寸而非 DPI 尺寸。
- **K5 (P1)** 头部下拉：普通头 + 张嘴/半张嘴 + 三种毁容头（治愈/未治愈）。
- **K6 (P1)** 表情下拉：None / Open / Closed / HalfClosed / Happy / Sad / Scared / Panic / Gone / GoneHealed。
- **K7 (P1)** 朝向：Turn around 整机镜像（X 取反、旋转角取反，缩放与位图一起翻），不使用 `*Back` 精灵。
- **K8 (P1)** 交互：整身自适配、拖拽平移、缩放滑块 + 滚轮、Centre 复位（重置缩放与滚动）。
- **K9 (P1)** 精灵查找：Head 找不到时到 Body 找（游戏加载器按文件名合并两个目录）。
- **K10 (P2)** 缺必需精灵清单：12 个基础件（headBack/eyeOpen/upTorso/downTorso/upArm/downArm/handF/handB/thigh/crus/foot/tail）；缺的可选表情不算安装错误。
- **K11 (P2)** 外链社区皮肤站；槽位缺失时给空态。
- **K12 (P2)** 单槽损坏 PNG 不能让整页崩溃（跳过该件、记日志）。

### L. Hub Home（公告与发布信息）

当前实现：顶部集中显示游戏状态、启动或设置入口及多人游戏入口。游戏目录、本地模组、Nexus 目录和 BepInEx 为可拖拽的概览卡，窄窗切为单列。松手时按卡片中心选择最近槽位，受影响卡片吸附到新位置后保存 `homeOrder`。公告从现有缓存读取，有内容时呈现。L1–L10 记录完整目标。

- **L1 (P1)** 顶部公告卡：发布者公告正文 + 发布时间；Check now（30s 冷却，按钮显示 `Check now (23s)` 倒计时）。
- **L2 (P1)** Previous announcements：本机保存、可回看最近 3 条（即使订阅源已不再列出）。
- **L3 (P1)** What changed in this build：从内嵌发布说明读 “What changed” 列表（`-` → `•`）；无文件时 “What changed notes are not available for this build.”。
- **L4 (P1)** Release information（可展开）：“Release information” 段，回落 “Testing note”；都无则 “No additional release information is available.”。
- **L5 (P1)** Links：Release history / Nexus page / Discord（配置里没有则禁用并 tooltip）/ Credits。
- **L6 (P1)** 配置频道：预发布构建读 `v1/prerelease/hub.json`，正式构建读 `v1/hub.json`；30 分钟刷新间隔，聚焦时推迟；聚焦即读缓存不发请求。
- **L7 (P1)** 只接受 https 链接，非 https 直接丢弃并隐藏对应按钮；公告必须有 Id + Message。
- **L8 (P2)** 在线/离线指示：绿/红状态点或文案“Announcements up to date.” / “Could not reach the Hub configuration.”。
- **L9 (P2)** 版本行：“Installed version: x.y.z”。
- **L10 (P2)** Credits：方形贡献者卡片（姓名、角色、描述、照片位；缺照片用同尺寸 “Pending Picture” 占位）。

### M. Nexus 凭据与直连下载

- **M1 (P1)** 保存/清除个人 API key：输入框密码态，Save / Clear；空值即清除。
- **M2 (P1)** 落盘加密：信封 `CHK1` + 12B nonce + 16B tag + AES-256-GCM 密文；目录 0700、文件 0600；Windows 用 DPAPI(CurrentUser) 包裹密钥，其它平台裸存 0600；解密失败提示重新输入（不崩）。
- **M3 (P1)** 兼容旧格式（裸 DPAPI blob），读取时重写为新格式。
- **M4 (P1)** 直连下载：`GET /v1/games/scavprototype/mods/{id}/files.json` → 选 `category_id` 1（MAIN）或 2（UPDATE）里 `uploaded_timestamp` 最新者 → `…/files/{fileId}/download_link.json` → 取 `URI` 下载到下载目录；文件名做非法字符净化；超时 5 分钟。
- **M5 (P1)** 错误文案：无 key / 403 / 非 Premium 分别给可操作提示，并且**永不**伪装成能下载。
- **M6 (P2)** 进度反馈：下载中状态、完成后提示“已放入下载目录，收件箱会询问是否安装”。

### N. Steam 启动

- **N1 (P0)** 必须经 `steam://rungameid/{appId}`（Proton 下直接跑 exe 会跳过兼容层，BepInEx 不加载）；先由游戏根反查 app id（比对各库已装游戏，或从路径向上找 `steamapps` 读 manifest 匹配 installdir）。
- **N2 (P0)** 回退链：系统 handler 打开 URL 失败 → `steam -applaunch {appId}`（Windows 用注册表 Steam 根下 steam.exe）→ 报错 “Could not reach Steam…”（含 app id）。
- **N3 (P1)** 找不到 manifest 时文案：“…cannot be launched through Steam. Start it from your Steam library instead.”。
- **N4 (P1)** Steam 库发现：Windows 注册表 3 处 + Program Files 兜底；Linux 6 处（含 Flatpak）并解符号链接去重；读 `steamapps/libraryfolders.vdf` 与 `config/libraryfolders.vdf`（现代 + 旧式两种布局）。
- **N5 (P1)** VDF 解析器：真 tokenizer（引号字符串、C 风格转义、`//` 注释、对象嵌套、无值键、深度上限 32）。
- **N6 (P1)** 状态栏反馈：“Asked Steam to launch Casualties Unknown.” / “Could not launch: …”。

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

### Q. 日志 / 诊断 / 崩溃报告

- **Q1 (P0)** 每会话一个 `Logs/Log yyyy-MM-dd_HH-mm-ss.log`；三级 INFO / ACTIVITY（`[Area] msg`）/ ERROR（含完整异常）；内存里保留最新 500 条供页面显示（新→旧）。
- **Q2 (P0)** 保留策略：会话日志、诊断日志、崩溃报告各留最近 5 个，超出删除最旧。
- **Q3 (P0)** Debug 页：实时活动列表（等宽字体）、Auto-scroll、Refresh、Clear view、Copy log、Open current log、Open BepInEx crash log（`LogOutput.log`，找不到再试 `LogOut.log`）、Create crash report、Open logs folder。
- **Q4 (P0)** 崩溃报告内容：Hub 版本、OS、运行时版本、配置与活动模组快照、本会话日志、未处理异常全文。
- **Q5 (P1)** 诊断日志内容：最近 10 分钟活动 + 环境 + 游戏/插件快照。
- **Q6 (P1)** CLI `--diagnostics`（无窗口）：打印版本/OS/用户名（root 标注）、数据目录（非绝对路径要报错）、日志目录、应用目录；检查三个内嵌资源存在与否；Steam 段列出库、app id、真实大小写、DLL 数量与非小写扩展名计数；输出 RESULT 行并以退出码表示成败。
- **Q7 (P1)** CLI `--selftest`（无显示器）：构建全部页面、设置向导与对话框各一次，报告 OK/FAILED；有皮肤时额外合成一次正面与镜像预览并校验件数（可落 PNG）。等价于 CI 冒烟。
### R. Multiplayer（虚拟局域网，P1）

> 实现状态（2026-11-17）：R2–R10 已落地并有单测；R1 按实现收窄；R11 条件未触发；双机联调与 Windows 实机未做。

- **R1 (P1)** 联机页只做虚拟局域网；Steam 联机仍走游戏内方式，不提供模式切换；切页不丢已填房间码。
- **R2 (P0)** 状态卡：Idle / WaitingPeer / Connected（虚拟 IP · 端口）/ Failed，另加两条前置提示——EasyTier 未就绪（下载说明 + 指定目录卡）、TUN 权限不足（仅 Windows 常显「需要管理员权限」）。Starting / Stopping 由按钮 busy 文案表达。
- **R3 (P0)** 首次使用下载 EasyTier 2.6.4（约 33 MB，sha256 校验），解压只取 core / cli / wintun.dll / Packet.dll；失败可再点一次重试（无断点续传）；可指定已装目录并持久化。
- **R4 (P0)** 开房：生成 C1 房间码，大号字显示、可复制；端口默认 7790 可改；离开前二次确认。
- 新版通过唯一的 EasyTier 房主通告自动发现端口；客人可手填端口限定候选。客人以独立的回环 TCP/UDP 转发入口连游戏。房主端口变化后更新转发，游戏内手动恢复。
- **R5 (P0)** 加入：粘贴房间码（大小写、`-`、空格不敏感，前缀可省，room.rs 20 个单测覆盖）；发现轮询 1.5 s，约 60 s 仍无房主时提示「还没找到房主」；「手动填 IP:端口」退路未做（P2）。
- **R6 (P0)** 已连接：显示虚拟 IP、角色、对端表（主机名 / 虚拟 IP / 本机标记）；延迟与直连/中继列需扩 `EasyTierMember`，P2；拿到地址不自动替玩家进游戏。
- **R7 (P0)** 错误文案：房间码错、权限不足、下载/网络、核心目录无效、启动失败、找不到房主、其它；不出现「内核」「RPC」「网络密钥」。`PortInUse` 与 `TunUnavailable` 未细分（P2）。
- **R8 (P0)** `multiplayer.json`（0600，原子写）只存 `lastRoom{role,code}`、`corePath`、`relayOverride`；密钥只从房间码在内存派生，不落盘、不进日志。
- **R9 (P0)** 同一时刻只允许一个隧道；重复开房或加入先停旧进程再起新的。
- **R10 (P0)** 提权：不自提权。Windows 用 `platform::elevated()`（`Shell32!IsUserAnAdmin`）判断当前进程，不足时状态卡常显提示「以管理员身份重新打开 Cuprum」，点击开房/加入直接报权限错；Linux/macOS 不做进程级预检查，由 EasyTier core 文件能力（如 `cap_net_admin+ep`）在 exec 时取得 TUN 权限。不弹 UAC、不循环重试。
- **R11 (P1)** 桥（W1–W6 条件触发）：`mp.state` 扩展 `transport` / `virtual_ip` / `lan_port` / `room_code`，`mp.join` 接受这些字段；联机 mod 作者确认前保留复制粘贴兜底。桥宿主与 C# 插件 MVP 已落地，Multiplayer 页尚未消费桥事件。
- **R12 (P1)** 单测：房间码往返/校验/多命中、CLI JSON、参数生成、release 解压；本机双实例、双机同/异 NAT、杀内核清理仍待实测。
- **S1 (P0)** 单文件自包含可执行（Windows exe + Linux）；内嵌：依赖目录、不兼容目录、发布说明（`Version {version}.txt`）、离线公告副本。
- **S2 (P0)** `Data/` 目录（可执行文件旁）优先于内嵌资源，允许用户手改目录数据；改动按文件时间戳重载。
- **S3 (P0)** 版本号来自二进制自述（编译期注入），并与发布说明文件名对应；启动时读它决定公告频道（预发布 / 正式）。
- **S4 (P1)** SemVer 解析与比较：`^v?\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$`；数值段按数值、数字段低于字母段、字母段忽略大小写比较；正式版高于同号预发布。
- **S5 (P1)** Linux 包：tar.gz + `README-linux.txt`（chmod 说明、可选 desktop entry）；desktop entry 在含空格路径下也能启动。
- **S6 (P1)** Windows：单 exe；DPAPI 可用；注册表探 Steam。
- **S7 (P2)** 发布流水线检查（GitHub Actions）：仅 main 能打 tag、版本可读、内嵌说明存在、tag 不重复、版本类型（预发布/正式）与 tag 一致、产物自报版本与 tag 一致。

- **S8 (P2, 暂不做)** 体积优化备选。实测现状（2026-11-17）：Linux 57.8 MB、Windows 56.7 MB、`Cuprum.zip` 23.0 MB、`Cuprum-setup.exe` 17.6 MB；打包 profile 已是 `opt-level=3` + thin LTO + `codegen-units=1` + `strip="debuginfo"`（见 justfile 顶部导出）。以下各项均未实施，按预估收益排序：

| 项 | 现状 | 做法 | 预估 | 代价 / 风险 | 决定 |
|---|---|---|---|---|---|
| nsh feature 裁剪 | 平台依赖开着 editor / emoji-picker / highlight / math / plot / rich-editor / term / shader 八项，而 `crates/app` 只 import `nsh_core::prelude` 与 `nsh_base::input` | 三个平台的 `features` 收成 `[]`（`nsh check` 已于 2026-11-17 临时验证通过并还原） | 57 → 约 35–40 MB | 需重跑 `just package-linux` 实测；生成的 `.nsh/rust/rust-*` 自带 `nsh-base` 的 `highlight`，未必能全砍 | 暂不做 |
| strip 符号表 | `strip = "debuginfo"`，保留符号 | 改 `strip = "symbols"` | -3~6 MB | 崩溃栈只剩地址，须另存 `.dbg` 才能回溯 | 暂不做 |
| 依赖降 opt | 全量 `opt-level = 3` | `[profile.release.package."*"] opt-level = "s"` | 约 -5% | 渲染与解码略慢，需先有渲染基准 | 暂不做 |
| panic = abort | 保持 `unwind`：nsh 靠它 catch 组件 panic 并显示错误界面 | 改 `abort` | -1~3 MB | 组件 panic 直接终止进程，nsh 错误界面失效 | 不做 |
| UPX 加壳 | 无 | 打包后加壳 | 约 20 MB | 杀软误报、启动解压开销，发行版尤其不合适 | 不做 |

> 量测注意：`just release` 只构建、不在 `.nsh/rust/target` 留产物（release 目录为空），精确 A/B 必须走 `just package-linux`（约 5 分钟）。

### T. 明确不复刻

- 自更新（0.0.8-pre.6 起移除，改用 Nexus 分发）——若需要，另立 ADR。
- 应用内卸载器（0.0.8-pre.5 加、0.0.9-pre.1 移除）。
- 外部 Developer Console（监视 LocalAppData 执行外部指令）与 `CH Uninstaller.cmd`。
- Supabase 公告、匿名 UUID 安装 ID、活跃安装统计。
- 旧 WPF Hub / Setup Wizard / HubContent.json 订阅源。

### U. 来源表与整合包（P2）

社区目录是从 Nexus 生成的，GitHub 或自托管的模组多半不在里面；来源表就是给这类模组补一条更新与下载的出路，不替代 Nexus。

- **U1 (P2)** 优先级：用户来源表 > 目录可选字段（`github` / `url`）> 元数据里的 Nexus id > 无来源（只显示本地信息，不给更新判定）。
- **U2 (P2)** 三种来源：`nexus`（内置，files.json 选文件）、`github`（内置，`releases/latest` 取 tag 与资产）、`custom`（用户写正则）。
- **U3 (P2)** **只有 GitHub 内置版本解析**：`tag_name` 去掉前缀 `v` 后按 S4 规则与本地 assembly／BepInEx 版本比较（两段 tag 如 v1.1 补成 1.1.0；四段仍拒绝）；资产由用户给的正则挑，没给就只提供 release 页链接。用户点 `Update` 时把匹配到的资产下到下载收件箱，再由收件箱的确认流程决定是否安装；不点则只给链接，绝不后台下载。（实现偏差：2026-11-15 的单模组升级在计划确认后直接安装，不经过收件箱；收件箱仍未实现。同日补：release 只发裸 DLL 也可升级，单 DLL 模组即使 release 改了文件名（`QoL Unknown.dll` → `QoL.Unknown.dll`）也替换唯一已装 DLL 并给 warning；未列入清单的 GitHub 模组在 release 版本更高时显示 Update。）
- **U4 (P2)** 自定义来源：`page` URL + `version` 正则（捕获组 1 = 版本）+ 可选 `download` 正则（捕获组 1 = 下载地址，相对地址按 page 解析）。正则用 `regex`，线性时间，允许用户写坏但不会卡死。
- **U5 (P2)** 抓取约束：只 GET、只 https、只带本应用 UA，不带 cookie 与任何凭据，不跟随到 `file:`/`data:`，响应上限 2 MB，超时 15 s，重定向最多 3 次。
- **U6 (P2)** 自定义来源一律拒绝 `nexusmods.com` 及其子域，提示改用 `nexus` 类型——既不抓 Nexus，也不伪装成别的东西。
- **U7 (P2)** 失败态可读：`source unreachable` / `version pattern did not match` / `no asset matched`；保留「Open source page」退路，同一会话不重复重试。
- **U8 (P2)** 来源表存 `appdata/sources.json`（`schemaVersion` + `entries[]`，每项含 `match`（dllNames / guid / name 任一命中）与 `source`）；也可放可执行文件旁 `Data/sources.json` 全局共享。
- **U9 (P2)** 表校验：正则编译失败、URL 非 https、`kind` 未知、`match` 全空的条目整条丢弃并报行号，坏条目不拖垮整表。
- **U10 (P2)** 缓存：来源解析结果 6h + ETag；GitHub 未认证限 60 次/小时，只在「已安装模组且用户打开详情或点检查」时请求。实现状态（2026-11-15）：Settings 可保存/校验/清除个人 GitHub token（与 Nexus key 同一 AES-GCM 信封，独立文件），有 token 时 release 检查带 `Authorization: Bearer …`；Test token 用 `GET /rate_limit` 显示剩余额度，失败不打断已有 Check。
- **U11 (P2)** 整合包：`CUPK1:` 分享码 = 来源表子集 + 模组名 / GUID / DLL 名 + 期望版本；导入只列缺失项与来源，逐个走「下载 → 收件箱 → 确认安装」既有流程，不静默安装。排在 M8：先把来源解析、缓存与失败态跑通，再做整合包。
- **U12 (P2)** 导出与导入都要确认，且只允许 https 来源；导入前把「会从哪些域下载」列出来。

### V. GitHub 清单与源管理（P2）

社区目录是从 Nexus 生成的，作者只在 GitHub 发版的模组常常不在里面。清单是项目单独维护的公开仓库：`sources.json` 人工维护条目，`releases.json` 由 Actions 预生成；客户端只读，不抓网页、不代提交。V1/V2 是清单的维护面与开关面，清单的读取与匹配随 GitHub 源本体落地。

实现状态（2026-11-15）：GitHub 清单读取、匹配、pin 与手动 Check 已落地（见 `docs/core/sources/overview.md`）；release 结果不缓存。GitHub 资产下载与单模组升级已接：`OutOfDate` 行可 Update，下载归档后先展示计划再 Apply，游戏运行时保持卡片阻塞、关游戏后需重新点 Apply；批量更新见 A13；未做收件箱中间层与 `Open release`；裸 DLL release 与「生效源为 GitHub 且 release 版本更高即显示 Update」已接；单 DLL 模组 release 改名时替换唯一已装 DLL 并给 warning。V1/V2 的编辑器与源开关仍在待办；Remote Mods 页已有手动刷新列表按钮（force=true，绕过 ETag），刷新成功后同时重建本地行，来源判定不会停留在旧清单。清单读取已接远程（2026-11-19）：默认从 `naroxeno/Cuprum-Store` 的 `main` 根 `manifest.json` 条件拉取，缓存 6 小时，启动时后台刷新，缓存缺失才回退本地 `<AppData>/Sources/manifest.json`；2026-11-19 已上传 26 条清单并验证 raw 可读；本机清单仍仅 2 条，作为离线兜底。

- **V1 (P2)** 清单 schema 编辑器：Settings → Mod sources → Edit manifest 打开，表单与原始 JSON 双视图，切换视图前先校验；表单含 `repo`（`owner/name`）、`name`、`match.guid` / `match.dll` / `match.name`（均多值）、可选 `asset.include` / `asset.exclude` 与 `notes`，`id` 从 `repo` 派生并去重。保存前跑与运行时同一套校验（`schemaVersion`、`owner/name` 形状、`match` 至少一项、正则可编译），错误定位到条目与字段，只拒绝坏条目、不整表报废。结果写成草稿 `appdata/GithubSourcesDraft.json`（粘贴上限 1 MB），不写远端仓库、不写游戏目录；另给 Copy JSON / Save as… 导出，由人自己提 PR。删除条目与覆盖导入要确认，且只影响草稿。编辑器内可对已安装模组做一次只读试匹配，列出每个条目命中的 DLL/GUID（不发网络请求）。
- **V2 (P2)** Settings 的 Mod 源管理：设置页新增 MOD SOURCES 区块，列出 Nexus 目录（只读、常开）、GitHub 清单（开关 / URL / Last synced / Refresh now / Clear cache）、用户来源表（U8 落地前显示为未配置）；顶部只读显示当前生效的优先级顺序，本版不做拖拽排序。关掉清单只影响解析、不删缓存；URL 必须 https，否则就地拒绝且不保存；写入只碰设置与缓存，不碰游戏目录。

### W. 游戏内联动（Bridge）

宿主 cuprum 与游戏进程（BepInEx 插件）之间的桥。协议契约见 `docs/bridge/protocol.md`，模块说明见 `docs/core/bridge/overview.md`。

- **W1 (P0)** 固定端点与握手：宿主只在游戏运行时监听 `127.0.0.1:41297`；插件直连该端口，token 或协议 major 不符即拒。不再写/读 `bridge.json`，token 是两端共享的固定常量（只防误连，不是安全边界）；端口被占用时在状态栏报错，不 panic。
- **W2 (P0)** 连接状态：状态栏显示“游戏未运行 / 游戏运行但桥未连接 / 已连接（pid）”，最近一次握手失败（坏 token、版本不符、忙）与端口占用也显示出来；Local Mods 每行按 hello 的 guid 快照标“运行中已加载”。桥的任何失败都不影响游戏启动，也不阻塞主线程。
- **W3 (P0)** 联机只读：Multiplayer 页顶部只读卡片显示 `mp.state` 的 available / running / client / server / host 与 KrokMpVersion；房间与玩家列表仍未接（CUCoreLib 没有公开 API），页面其余部分仍是 EasyTier。
- **W4 (P0)** 联机控制：`mp.host` / `mp.join` / `mp.leave` 走 `control` 档，默认关闭，由 Multiplayer 桥卡片的「游戏内控制」开关开启（只授权 `dev.cuprum.bridge` 的 `mp.host` / `mp.join`）；房主在桥会话就绪时自动开房一次，客人在隧道连上后自动加入、最多 3 次退避（0/3/8 秒），两边都保留手动按钮与重试；`denied` / `invalid_params` 立即停。`mp.kick` 走 `mutate`，逐次确认。游戏房间端口自动检测：桥经 `mp.state` 上报游戏实际监听端口，应用按「上报 > 手填 > 默认 7790」选端口并显示来源（自动检测 / 手动 / 默认）；游戏在房时手填只提示不一致并可一键采纳，不静默换号；端口变化经 350ms×2 采样与 6 秒窗口确认后重建隧道，房主侧跟随，客人侧提示「房主已换房，请用房间码重进」。四类交接：进入房间、换房/重进、游戏退出、房主离开或换端口。
- **W5 (P0)** 存档只读：`save.list` / `save.current` 显示槽位与时间；存档备份归存档 mod 自己管，`backup` 模块不接管。
- **W6 (P0)** 存档危险操作：`save.save` / `save.load` / `save.restore` 一律 `mutate`，两段式确认写清“当前进度将丢失”与目标槽位。
- **W7 (P1)** 皮肤 mod：`skin.current` / `skin.list` 只读接入 Skins 页；`skin.apply` / `skin.reload` 走 `control`。
- **W8 (P1)** 权限管理：设置页的桥区块列出每条命令与三档权限，默认只读；任何授权变更写日志（旧值、新值、来源）。
- **W9 (P2)** 第三方接入：发布 `CuprumBridge.Core` 的接入说明与最小示例，协议文档作为跨语言契约。
- **W10 (P0)** 安装入口：本地模组页底部的联机组件卡片显示安装版本、禁用与连接状态，提供安装或重新安装入口。优先使用 exe 同目录的 `CuprumBridge.zip`，其次工作区 `dist/bridge/CuprumBridge.zip`，都没有时用文件选择器；安装走 staging → plan → apply（含备份），固定目标 `Plugins/CuprumBridge`，只接受归档根或单一顶层目录下、名称精确匹配的 `CuprumBridge.Plugin.dll` 与 `CuprumBridge.Core.dll`（大小写不符、多层子目录或额外文件都报错），并校验 GUID `dev.cuprum.bridge`，目标被 Links 托管时拒绝。标准双 DLL 在固定目录下合并显示，散装、额外 DLL 和档案托管条目仍按普通模组显示。批量操作仍涵盖桥，详情说明其范围。安装不写 Store、Links 或 profile。

实现状态（2026-11-21，实验性，不发布）：W1 已落地——Rust 宿主固定监听 `127.0.0.1:41297`，有握手、单会话、命令表、权限、审计与 14 个回环集成测试；token 是两端共享常量，不再落盘发现文件。W2/W3 已接线：app 在检测到游戏进程或从 cuprum 启动游戏时开始监听、游戏退出后停止（Linux/Proton 下 exe 常是 wine preloader，按进程 cwd 与 cmdline 兜底识别）；状态栏三态加最近握手失败，Local Mods 标“运行中已加载”，Multiplayer 顶部只读状态卡；桥失败只进状态，不阻塞启动或主线程。C# `CuprumBridge.Core` + `CuprumBridge.Plugin` 能编译（`dotnet build -c Release` 无警告，未真机加载），实现 `hello`、10 秒心跳与 `mp.state` / `mp.host` / `mp.join`；`mp.leave` / `mp.kick` / `save.*` / `skin.*` 回 `unavailable`。W4 已接线：桥卡片开关、房间卡「游戏内房间」区块（状态、地址、手动开房/加入与两段式确认、重试与错误行），权限在运行中即时生效，自动逻辑有 15 条纯函数单测；QuickTest 未真机验证，仍按实验性处理。W5–W9 未开始。插件未打进 Cuprum 安装包，需 `just package-bridge` 单独生成；Local Mods 底部已有独立安装区块（W10），可直接用该 zip 或用户自选 zip 走现有安装链路。 2026-11-21 本波：`mp.state` 增加主机监听端口（仅 running && server），`Hub::game_room_port` / `start_game_host` 回读校验，端口选择、占用检查与房主换端口重建（350ms×2 / 6 秒窗口）落地；app 增加端口来源三态与重新检测、游戏内直接开房的 Hosting 相位、四类交接提示。自动基线：377 单测 + 14 集成（桥集成测试用 `start_at(0)` 注入临时端口，可与真实游戏并行）、app 25 条、`just build-bridge` 与 `dotnet build -c Release` 0 警告、`just package-bridge` 产出 0.1.1 的 zip；clippy 只剩已知既有告警。真机联调仍未做（R1–R11 待搭档），QuickTest 语义仍未真机确认，W4 保持实验性；用例与裁决见 `docs/bridge/w4-tickets/README.md` 与 `docs/bridge/w4-tickets/decisions.md`。

边界：不做通用 RPC、不做任意文件读写、不做进程注入；命令表只增不删；Nexus key 与 GitHub token 永不进桥。

### X. BepInEx 自动安装（P0）

模组要加载，游戏目录里必须先有 BepInEx。此前这一步交给用户自己下载解压，界面只提示“未检测到 BepInEx”；X 把「下载 → 校验 → 计划 → 确认 → 应用」接进来，让装完模组的人不会卡在运行时缺失。BepInEx 本体不是模组：它有自己的版本线、自己的文件归属（core、doorstop 注入器）和必须与可执行文件同级的文件，所以不复用模组安装的归属规则，也不允许被普通模组覆盖。

- **X1 (P0)** 版本选择：默认 BepInEx 5 LTS 最新版（5.4.23.6），可切到 6（Mono，标注 experimental）。两条发行版各自 pin 死版本、文件名、URL 与 sha256，不查询更新、不跟随“最新”。理由：5 与 6 的资产布局与文件清单不同，自动追新版会在上游改结构时静默装错。
- **X2 (P0)** 下载与校验：落 `<AppData>/Cache/Downloads/<stamp>-<pid>`，按 pin 的 sha256 校验；不符就删掉重下一次，仍不符即失败，不进入解包。校验和是下载完整性的唯一证据，哈希不符的包不进游戏目录。
- **X3 (P0)** 两段式：准备阶段只下载、解包到 staging 并生成计划；界面列文件数、Replace/Create、目标根、warnings 与 conflicts，用户确认后才写入；取消删除 staging。破坏性操作必须先给出范围并确认。
- **X4 (P0)** 白名单：只安装 `BepInEx/` 下除 `config`、`plugins`、`patchers` 及其子树之外的文件，以及游戏根的 `.doorstop_version`、`doorstop_config.ini`、`changelog.txt`、`winhttp.dll`；归档其余文件跳过并记 warning。原因：三棵子树是用户数据；doorstop 必须与可执行文件同级才能注入；上游包里的示例插件与工具不能顺手进游戏目录。
- **X5 (P0)** Fresh 与 Repair：未安装走 Fresh，目标已存在一律 conflict（防止误覆盖别的安装）；已安装或不完整走 Repair，只替换白名单内的既有普通文件，symlink 与目录仍是 conflict，`BepInEx/config` 与 `BepInEx/plugins` 永远保留。Repair 前有二次确认，说明替换范围与备份位置。两种模式完成后都确保 `BepInEx/plugins` 存在，作为后续模组安装的落点。
- **X6 (P0)** IL2CPP：游戏根存在 `GameAssembly.dll` 时直接拒绝——BepInEx 5 与 6 Mono 都不加载；状态行写明原因并禁用按钮，不给“试一下再说”的入口。
- **X7 (P0)** 运行中拒绝：准备与应用前都查游戏进程，运行中返回 `GameRunning` 并提示先关游戏；Repair 有备份，但不在游戏运行时写文件。
- **X8 (P1)** 入口：Settings 的 BepInEx 区块（状态、版本选择、Install/Repair；计划确认与取消在右侧任务中心的 BepInEx 卡里）；Local Mods 空态的「安装 BepInEx」按钮（已完整安装或 IL2CPP 时不显示；没有游戏目录时引导到 Settings，不 panic）。

实现状态（2026-11-19）：core 的 `install::bepinex` 与 `Hub::{bepinex_status, prepare_bepinex, finish_bepinex}` 已落地，8 个单测覆盖白名单、发行版 pin、路径越界、校验、检测、IL2CPP、Fresh 冲突与 Repair；UI 已接 Settings 区块、Repair 确认弹层、任务中心 BepInEx 卡与 Local Mods 空态按钮。修复的备份写入 `<AppData>/Backups`（与模组安装同一条备份链），界面不承诺备份在游戏目录内。未做：升级/降级到另一条版本线、卸载、6 的 IL2CPP 支持。

### Y. 远程模组页（P1）

远程页可同时搜索 GitHub 清单与 Nexus 快照，并按来源筛选。显式 Nexus ID 唯一匹配时合并条目，两页共享安装状态；用户选择来源后沿用该来源的安装预览或 Nexus 浏览器入口。

V 的清单只定义文件与校验，界面里没有入口，用户看不到清单里有什么，也不知道哪些已经装了。Y 把清单变成只读列表：浏览、搜索、过滤；已装的行直接按清单更新，未装的行直接走首次安装。页面不联网、不抓 GitHub、不改清单，数据来自 core 启动时装载的清单：优先远程缓存，缺失时回退 `<AppData>/Sources/manifest.json`。

- **Y1 (P0)** 入口与索引：侧栏「模组」树的第二项（页面索引 1）；页头与状态栏显示「模组 / 远程模组」。清单文件不存在时仍显示 Nexus 目录，并提示清单路径。
- **Y2 (P0)** 数据：使用来源清单与 Nexus 缓存；行内分别显示来源和已知版本，GitHub 发布标签按需查询，已装时附本地版本。
- **Y3 (P0)** 匹配：用清单 matcher（guid / dll / name）与已装模组匹配；同一 entry 命中多个已装模组时按 guid > dll > name 取最优，与 `sources::best_match` 的优先级一致。
- **Y4 (P0)** 搜索与过滤：按名称、仓库、Nexus 作者和描述搜索；安装状态与全部 / GitHub / Nexus 来源筛选可组合；每页 50 行（`NEXUS_PAGE_SIZE` + `page_slice`）；搜索词、过滤与页码只在内存里，不写设置。
- **Y5 (P0)** 安装：`Hub::prepare_remote_install(entry)` 先做依赖门禁（G7），通过后下载、staging 并生成 `PackagePlan`，成功即交给任务中心（A12）的安装卡；卡片里的 Apply 走 `Hub::apply_package`，载荷先进 Store，再部署至已确认的 Plugins 目标，保存账本后提交活动档案。依赖检查被阻断时不进 pending，改为显示任务中心的依赖卡；准备期间与已有 pending 或依赖待处理时所有行按钮一起禁用；同一时间只接受一份 pending，后来的计划直接丢弃 staging 并提示先处理已有更新。
- **Y6 (P0)** 更新：已装行复用 `prepare_update`，来源固定为该行的 GitHub 仓库与 asset（精确名缺失时仅回退到唯一同形的版本号资产，同形多资产报错），不再按 Nexus Premium 重新选源；生成 `PackagePlan` 后同样跑 G7，阻断时显示依赖提示；若下载包内版本低于已装版本，则拒绝并清 staging，不允许借更新降级；由 `Links.json` 托管的条目允许更新：新版本进 Store 后替换活动档案里的同 `modId` 条目，并重排链接，不再以 `ManagedByProfile` 拒绝。更新不会自动续跑，装完依赖后需要用户再点一次更新；同样进任务中心的安装卡。
- **Y7 (P1)** 空态：清单缺失、清单无条目、过滤后为空三种情况分开提示；只有清单缺失时显示路径小字。
- **Y8 (P1)** 语言：新增文案全部走 `nav.mods` / `nav.remote_mods` / `nav.breadcrumb` / `remote.*` / `dependency.*` / `panel.dependencies`；界面不出现 sha256、staging、plan、文件数等实现词。
- **Y9 (P0)** Thunderstore 单包：远程模组默认展示 Thunderstore，GitHub 与 Nexus 仍可通过来源筛选打开。浏览 CU 社区分块目录、选精确版本，任一分块刷新失败时保留最后一次完整目录。普通 Plugins 包在任务中心确认后入库，再部署到活动档案。待安装依赖由 Y10 处理。版本冲突、已有包或插件冲突，以及包含 loader、patchers、config 的包均阻止整包安装。来源限定的包身份独立于 DLL 的 GUID 和版本。
  `BepInEx-BepInExPack-5.4.2305` 由已安装的完整 Mono BepInEx 5 运行时满足，最低版本为 5.4.23.5。普通模组依赖仍要求当前档案启用精确版本。
- **Y10 (P0)** Thunderstore 依赖预览：准备安装时递归展开精确版本，以依赖优先的顺序在任务中心显示已满足、待安装和阻塞项。相同依赖只列一次，检测循环、目录缺项、版本冲突与档案内禁用或部署失效的条目。依赖全部满足时可沿用单包确认流程。无阻塞的新增包可一次确认安装。整组先暂存、入库，再按依赖顺序部署，最后提交活动档案。中断后任务中心可离线继续。档案记录直接选择与自动安装原因，并提示失去引用的自动依赖。CUCoreLib 与缓存的 Thunderstore 包内容一致时可直接复用。本地或 GitHub 部署的 DLL 若只匹配 GUID 和插件版本，须明确确认复用，确认绑定文件 SHA-256。

当前接线：`crates/app/src/app_state/remote.rs` 负责行模型、过滤、分页和 GitHub 安装及更新，Thunderstore 的刷新与安装入口在 `app_state/remote/thunderstore.rs`。普通单包走 `PackagePlan → Store → Plugins → Links.json → 活动档案`，Thunderstore 多包按 Y10 使用续装记录。BepInEx 本体使用专用计划和 `apply_install`，旧 `plan_download` 保留兼容入口。GitHub 清单缓存 6 小时并使用条件请求，Remote Mods 页可手动刷新。GitHub 发布版本按需查询，资产精确名缺失时只接受唯一同形的可安装资产。 [部署与提交](../core/profiles/overview.md#部署与提交)

边界：只读清单，不在应用内编辑或抓取；不重托管模组、不伪造下载 URL；游戏进程检查、路径越界与目标已存在由 core 拒绝，界面只展示错误。

### Z. 内容库与档案（P1）

`Store` 保存各版本的不可变载荷，`Links.json` 记录实际部署归属，`Profiles/<name>.json` 记录期望部署的版本，`Profiles/active.txt` 指向当前激活的档案。「模组档案」位于本地模组之后，分「配置档案」与「内容库迁移」两块。

- **Z1 (P0)** 档案列表：读 `ProfileStore::list()` 与 `active()`，逐行显示名称、当前标记和 `load(name).entries.len()`；启动时（`Ui::new` 之后）在 worker 里读一次，操作成功后自动刷新，另有「刷新」兜底，不做轮询。没有档案时显示说明与新建入口。
- **Z2 (P0)** 新建：名称输入 + 「从当前部署创建」与「新建空白」。「从当前部署创建」按 `Links.json` 的模组 ID 去重，优先保留活动档案中同 ID、同版本的启用条目，其余根据账本创建条目。空白档案的条目列表为空。名称只允许 `[A-Za-z0-9._-]`，排除 `.` 和 `..`。同名覆盖前二次确认，覆盖时保留原激活状态。
- **Z3 (P0)** 应用：先调用 `plan_profile(name)` 生成操作列表，内联确认显示操作数并说明会改动 Plugins、游戏必须关闭。确认后在 worker 调用 `apply_confirmed_profile`，重算并逐项比对已确认的操作列表。范围变化时需要重新预览。预览与确认后的复核都会检查未托管目标占用，发现冲突时显示路径并停止部署。部署中途失败时显示已完成数、总数和原因，同路径替换失败会尝试恢复旧目标。部署与账本保存成功后提交激活标记，提交失败单独报告。
- **Z4 (P0)** 删除：二次确认；删除当前档案先 `set_active_profile(None)` 再 `profiles().remove(name)`。删除只删档案文件，不回滚已部署文件，确认文案写明这一点。
- **Z5 (P0)** 扫描迁移：列出 Plugins 模组的名称、本地版本、GitHub 来源候选、默认动作与跳过原因。默认导入原文件，允许逐项选择 GitHub 重装。扫描只读，已禁用、已托管、内置 Bridge、缺版本和目标冲突等条目列明原因。
- **Z6 (P0)** 执行迁移：本地导入保留原版本与文件。GitHub 重装先校验插件身份与依赖，显示旧版本、包内版本、整体备份范围和新目标，明确确认后允许同版本重装或升级。降级和无法可靠判定版本时可选本地导入。游戏关闭后核对确认范围，复用 Store、Links 和 Profiles 部署。逐项报告结果与备份位置，所有成功项进入同一新建并激活的 `adopt_*` 档案。
- **Z7 (P1)** 语言与实现词：新增文案全部走 `nav.profiles` / `profiles.*`（en / zh-CN / ja），界面不出现 plan、staging、manifest 等实现词；破坏性操作的范围写在确认框里。
- **Z8 (P1)** 线程与一致性：档案操作在 worker（`spawn_worker` + `blocking`）里执行，UI 线程读取信号。档案切换更新 Plugins 根层部署、`Links.json` 和激活状态。`configOverrides` 只持久化，BepInEx 本体与 `config` 不参与档案部署。
- **Z9 (P1)** 重命名：档案行内「重命名」展开输入框，预填原名；提交时 core 校验名称字符集、目标不存在与原名不变，成功后就地刷新列表。重命名不改变激活状态：激活档案改名后 `active.txt` 跟随新名，已部署文件不受影响；不做同名覆盖确认，目标重名直接报错。

当前接线：`crates/app/src/app_state/profiles.rs` 负责行模型、worker 与错误映射，`crates/app/src/pages/profiles.rs` 负责视图与内联确认。更新未迁移的散装模组时会备份旧件，再部署 Store 版本。整合包（CUPK1）、档案页的配置覆盖编辑及条目级编辑、迁移撤销和内容库删除入口仍未接入。 [档案与部署](../core/profiles/overview.md) · [迁移](../core/adopt/overview.md)

边界：迁移只处理 Plugins 下的散装条目，被跳过的条目原样保留；删除档案不回滚已部署文件；档案应用只按 `Links.json` 重建 Plugins 根层部署，不触碰 `BepInEx/config`；路径越界、游戏运行中与目标冲突由 core 拒绝，界面只展示错误。

---

## 3. 本地数据布局（应用数据根）

以下列出已实现的默认路径。应用数据根通常是 Windows 的 `%LOCALAPPDATA%\Cuprum`、Linux 的 `$XDG_DATA_HOME/Cuprum`（默认 `~/.local/share/Cuprum`）或 macOS 的 `~/Library/Application Support/Cuprum`。Store 和备份根可通过设置指定。 [平台目录](../core/platform/overview.md) · [内容库](core/store/overview.md)

```
<appdata>/
  Settings.json
  Theme.toml                     # 可选的本地主题
  Store/mods/<modId>/<version>/  # payload/ 与 entry.json
  Profiles/<name>.json
  Profiles/active.txt
  Links.json
  Thunderstore-install.json      # 多包安装的续装记录
  multiplayer.json
  Tools/easytier/<version>/
  UniversalMetadataCache.json    # 社区目录 6h
  UniversalMetadataHttpState.json  # ETag / Last-Modified
  HubConfigCache.{stable|prerelease}.json
  HubConfigHttpState.{stable|prerelease}.json
  GithubSourcesCache.json        # GitHub 清单缓存 6h
  Sources/manifest.json          # 可选的本地清单
  source-choice.json            # 模组来源偏好
  Cache/Thunderstore/packages.json
  ImportedModlist.json
  Backups/<备份目录>/
  Cache/Downloads/<stamp>-<pid>/<asset 文件名>
  Staging/<nanos>-<pid>/
  IconCache/<sha256 前 32>.img
  Logs/Log yyyy-MM-dd_HH-mm-ss.log
  Crash Reports/...
  NexusApiKey.dat / NexusApiKey.key
  GithubToken.dat / GithubToken.key
```

插件目录只由用户指定，Hub 不复制游戏文件到仓库；所有路径判断都基于“真实大小写解析后的绝对路径 + is_inside”。

---

## 4. Rust + nsh 落点

### 4.1 已验证的 nsh 能力（Rust 侧）

- `nsh_core` Rust app：components / signals / styles，一套模型多平台（Windows、Linux、macOS、iOS、Android、Web）。
- 文件与文件夹：`pick_paths(OpenDialog::files()/folders()/files_and_folders())`、`pick_save_path(SaveDialog)`、`open_path`、`reveal_path`、`move_to_trash`，均为 await 的任务；取消返回 `Ok(None)`。
- 对话框：`Dialog`（自定义浮层，覆盖在原生层之上）与 `AlertDialog.show`（平台原生 alert/action sheet）。
- 剪贴板：`Clipboard.writeText / readText`。
- 存储：`Storage.getItem / setItem`（每 app 私有，无需 capability）。
- 通知：`Notifications.show / on`。
- 图片：`Image` 元素 + `objectPosition`；远程图片受 `capabilities.network.hosts` 限制，本地资源始终允许。
- 主题：语义色绑定 app 的色板信号，切换时刷新现有样式。
- 打包：`nsh run/dev/check/build/package`，`nsh.json` 里声明 capabilities。

### 4.2 需要 Rust 自己实现的部分（nsh 不提供）

| 需求 | 建议 |
|---|---|
| HTTP + 条件请求 | `reqwest`（rustls）+ `ETag`/`If-Modified-Since`；超时 15–20s；UA `CasualtiesHub/{version}` |
| JSON | `serde`/`serde_json`；社区的 `[JsonExtensionData]` 容错字段用 `#[serde(flatten)] HashMap<String, Value>` + 大小写不敏感键查找 |
| 版本提取（自定义来源） | `regex`（线性时间，无回溯爆炸）；用户正则的捕获组 1 即版本／下载地址 |
| GitHub Releases | 只调 `api.github.com/repos/{o}/{r}/releases/latest`，取 `tag_name` 与资产名；未认证 60 次/小时，必须缓存 |
| zip / 7z / rar | `zip`、`sevenz-rust`、`rars`（纯 Rust RAR，库依赖，不调外部二进制）；统一抽象成 `ArchiveReader`，出口做 zip-slip 校验；RAR 解不出时再尝试 PATH 上的 `unrar`（可选兜底，需用户已安装） |
| 目录变化监视 | `notify`（inotify / ReadDirectoryChangesW / FSEvents）；Windows 用独占打开判定完成，Linux 用稳定大小×3 |
| PNG 解码 + 合成 | `image` 解码 + 自己的变换（平移/旋转/缩放/排序/ZIndex），输出位图给 nsh `Image` |
| .NET 程序集元数据 | `dotnetdll` 0.4（读写 CLI metadata）：`Assembly` 表取版本、Custom Attribute 解 `BepInPlugin(string,string,string)` blob（prolog `0x0001` + 3 个 SerString）；只读不加载。解不出时不自己写 CIL 解析器，降级只读 Assembly 版本 |
| 凭据加密 | `aes-gcm` + 随机 nonce；Windows 用 `windows` crate 调 `CryptProtectData`/`CryptUnprotectData`（DPAPI CurrentUser）；Linux 落 0600（可选 `keyring` 走 Secret Service） |
| Steam 库与 VDF | 自写 KeyValues tokenizer（照上游规则）+ `steamlocate`（或自写路径扫描）；注册表用 `windows`/`winreg` |
| 进程启动 / URL | `open` crate 或 `std::process::Command`；scheme 白名单 http/https/steam |
| 日志与崩溃 | `tracing` + 自定义文件 writer（会话文件、保留 5 份）；`std::panic::set_hook` 生成崩溃报告 |
| 版本比较 | 手写 SemVer（规则见 S4），不要直接用 `semver` crate 的预发布序（差异点：数字段 vs 字母段的比较方向） |
| 平台差异 | 用一个 `platform` 模块收口：appdata 根、Downloads 默认值、DPAPI、注册表、inotify 提示 |

### 4.3 需要先做 nsh 验证（spike）

1. **大列表与网格**：50+ 卡片、封面异步加载、列表内展开详情、保持滚动位置；是否虚拟化、是否支持 ZIndex/浮层（详情浮层压在网格上）。
2. **像素样式与缩放**：1x/2x/3x 整数缩放下 1px 双框、像素字体字距与描边是否精确对齐（Linux 软件渲染下发虚与否）。
3. **自绘位图合成**：把合成结果交给 `Image` 显示像素级精确（无插值）、可缩放平移（Viewbox 等价物）。
4. **文件监视 + 后台任务 → UI 线程**：`notify` 线程回调如何安全更新 signal/状态栏。
5. **模态与确认**：`Dialog`（自定义）与 `AlertDialog`（原生）在 Windows/Linux 的表现，以及“确认后才执行”的 await 链。
6. **窗口装饰**：Linux 客户端装饰、标题栏自定义、拖拽区域。
7. **单文件打包 + 内嵌资源**：资源作为 Rust `include_bytes!/include_str!` 还是外部 `Data/` 覆盖；二进制体积。
8. **CLI 参数**（`--diagnostics`/`--selftest`）与无显示器自检：nsh 是否有 headless 测试模式（文档有 `nsh test`，需确认能否无窗口构建页面）。

### 4.4 建议的 crate / 模块骨架

```
cuprum/
  crates/
    app/            # nsh UI：components、pages、状态栏、导航、palette.rs（调色板 token 与缩放）；不联网
    core/           # 领域模型 + 设置 + 服务（无 UI 依赖，可单测）
      paths.rs      # appdata / resolve_chain / is_inside / downloads（本地目录，不是网络）
      settings.rs   # 模型 + 迁移 + 容错
      network/      # 唯一联网层：HTTPS、条件请求、重定向/超时/UA、响应上限、下载落盘
      nexus.rs      # 直连下载（files.json / download_link；传输走 network）
      metadata.rs   # 社区目录 + 缓存（经 network 拉取）
      hubconfig.rs  # 公告频道 + 缓存（经 network 拉取）
      mods.rs       # 扫描 / 版本证据 / 更新判定 / 开关
      archive.rs    # 分类 / 计划 / 安装 / 覆盖检查
      catalogs.rs   # 依赖 / 不兼容目录
      modlist.rs    # CUH1 编解码
      sources/      # 来源解析：nexus / github / custom + 用户表 + GitHub 清单 + CUPK1
      protect.rs    # 受保护资源
      backup.rs
      skins.rs      # 槽位发现 + 骨架合成
      steam.rs      # 库扫描 / appid / 启动
      logs.rs       # 会话日志 / 崩溃报告
      cli.rs        # --diagnostics / --selftest
  docs/FEATURES.md
  nsh.json
```

核心服务必须**不依赖 UI**：上游最值得照搬的架构决定就是把所有危险操作放在 service 里，UI 只做展示与确认；这样 `--selftest`/`--diagnostics` 与单元测试才有意义。

---

## 5. 里程碑建议

| 里程碑 | 内容 | 验收 |
|---|---|---|
| M0 骨架 | nsh 工程、导航、主题系统、设置读写、状态栏 | 能在 Linux/Windows 起窗口、切 6 页、设置持久化 |
| M1 游戏路径 + 本地模组 | B、E1–E9、E17 | 指向真实游戏目录能列出模组、开关、删除、更新判定正确 |
| M2 安装与收件箱 | D、F | 下载 zip → 自动询问 → 装进 Plugins；四类分类正确；覆盖有警告 |
| M3 Dashboard + 元数据 | C（除直连下载）、G | 目录 6h 缓存、搜索/过滤/排序/18+/双视图/详情/右键 |
| M4 凭据 + 直连下载 + Steam | M、N | 有 key 走官方 API；无 key 打开 Files 页；Launch Game 生效 |
| M5 分享码 + 保护 + 备份 + 皮肤 | H、I、J、K | 生成/导入分享码；保护→破坏→还原；皮肤预览与游戏内一致 |
| M6 Hub Home + 外观 + 日志 | L、O、Q | 公告频道正确、像素调色板与整数缩放落地、诊断/自检命令可用 |
| M7 打磨 | P2 项、多人占位、打包发布 | 单文件产物 + README-linux + 资源内嵌 |
| M8 来源表（P2） | U | GitHub tag 能判更新、自定义正则能读出版本与下载、坏条目被丢弃且有行号、CUPK1 导入只走确认流程 |
| M9 桥（W1–W6，P0） | W1–W6 | 三端能连上；坏 token 与协议版本不符被拒；联机状态进 Multiplayer 页；读档/写档前有逐次确认 |

---

## 6. 风险与待定

- **K 皮肤合成**是最容易“看起来像但不对”的部分：节点变换、像素单位、镜像方向必须逐项对齐上游常量（本文已列 8 px/unit 与 17 节点），否则用户一眼看出错位。
- **.NET 程序集读取**：`dotnetdll` 覆盖 `Assembly` 版本与自定义属性解码，但它仍偏年轻；若 `BepInPlugin` 的 blob 解不出，只读 Assembly 版本并显示“No version evidence found”，不自己写解析器。
- **像素字体覆盖**：Fusion Pixel／Ark Pixel 均为 OFL 可内嵌，但生僻汉字与特殊符号可能缺字形，需要回退链与缺字日志，否则界面会出现空白方块。
- **nsh 生态成熟度**：桌面端自绘控件、虚拟列表、运行时主题、文件对话框在 Linux 上的可靠性都要靠 spike 定论；建议 M0 阶段就把 4.3 的 8 项验完，再定是否保留某些视觉细节（如像素字体在 2x/3x 下的字距与描边对齐）。
- **不自更新**意味着分发完全靠 GitHub Releases：用户手动下载新版本覆盖（Linux 侧可另发 AUR/包管理器配方）；若将来要加自更新，必须单独设计签名与回滚，不复活被移除的 zip 替换流程。
- **社区目录依赖第三方仓库**（`jimmyking9999999/Metadata-generator`）：需要容错、离线缓存与明确的“数据可能不全”提示（上游 README 已列此限制）。
- **桥的 macOS 端**：Steam macOS 没有 Proton，`steam://rungameid` 拉不起这个 Windows 游戏，macOS 只能是“配置器 + 宿主”，bottle 由用户手动指定；`platform` 也还没有 macOS 面，桥的 macOS 路径排在它后面。
