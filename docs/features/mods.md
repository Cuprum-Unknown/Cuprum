# 游戏目录、安装与档案

## 游戏翻译

- 仅面向 Windows 和 Linux/Proton 上的正式版（4576490）。选择游戏目录后可发现 Lang 顶层文件、导入玩家制作的完整 JSON、并存同语言的不同译本。无需安装 BepInEx。游戏自带、游戏内下载和自行放入的既有文件只读。每份译本按安装共享，实际语言由玩家在游戏内选择。
- 列表和预览以纯文本显示译名，省略游戏的颜色、字号和常见字形标签，保留版本后缀和原始 JSON。
- 预览列出本机 EN 版本和四组字典的非空键覆盖量、占位符差异、目标路径。更新从该受管行重新选择文件，保持游戏中的文件名。移除先在游戏内换用其他语言，确认后只移除该文件。外部修改、丢失或路径异常保留现场。见[加载规则和边界](../core/hub/localization.md)。
- 导出档案时单独授权每份附带译本，含译本才使用 v2 混合包。档案导入成功后可逐份预览并确认，或跳过译本。译本安装失败不撤销档案。

## 档案整合包（U12）

在档案页确认导出 `.cupkg`，手动模组默认只引用；只有逐项确认分发权才能内嵌。导入本地文件或 CUR 元包快照时列出来源、版本、启停、自动依赖、内嵌项和阻塞项。离线预览列出待下载项和可能访问的 HTTPS 主机；确认后才补齐缺失的 CUR 与 Thunderstore 锁定版本。Nexus、旧 GitHub 和手动项缺失时，需自行补齐后重试。确认后发布为新档案，不合并、不覆盖原档案。详见[格式和边界](../core/profiles/cupkg.md)。

导出预览单列留在本机的迁移资源目录，例如 `CustomSprites`。这些目录不计入模组数，也不占用内嵌授权序号。只有资源的档案无法导出空包。

导出时按 Thunderstore 缓存中的精确版本补全缺失的依赖声明，仅修改导出清单。无法读取缓存或找不到精确版本时阻止导出并提示刷新目录。多报依赖或版本冲突时拒绝导出。在线补齐仍严格匹配，声明不符时用当前界面语言显示包名、版本、缺少及多出的依赖。

状态与其他领域见[功能索引](../FEATURES.md)。

### B. 游戏目录识别

- **B1 (P0)** 设置里可选三种粒度：游戏根 / `BepInEx` / `BepInEx/Plugins`；内部统一解析出 Plugins 与应用根（Proton 常建小写 `plugins`，必须逐段大小写不敏感解析，但返回真实大小写路径）。
- **B2 (P0)** 自动检测：Steam 库清单 → `steamapps/common/*` 中含 “Casualties” 的目录；超时/失败返回空（不阻塞启动）。
- **B3 (P1)** 检测对话框：说明“不知道游戏在哪就无法判断已安装什么”，提供 Detect automatically / Choose folder… / Open Settings；检测成功回写设置并提示。
- **B4 (P1)** 路径安全：所有拼接都走“解析真实子项 + is_inside 校验”；比较规则 Windows 大小写不敏感、Linux 敏感（否则 Linux 上会把不同文件当同一个，涉及删除时是数据事故）。
- **B5 (P1)** 下载目录默认值：读 XDG `user-dirs.dirs` 的 `XDG_DOWNLOAD_DIR`，成功解析且存在才用，否则 `~/Downloads`。

### E. 本地模组管理

- **E1 (P0)** 扫描 `Plugins` 下一级：目录型模组、`.dll`，以及禁用态 `.dll.disabled`；按名称排序。
- **E2 (P0)** 每项信息：名称、安装版本、期望版本、Assembly 版本、BepInEx 插件版本、文件修改时间、GUID、Nexus URL、DLL 路径列表、来源路径、是否禁用、是否过期、缺失依赖、冲突、已知 bug、是否被分享码请求。
- **E3 (P0)** 版本证据展示：“Assembly x | BepInEx y | Modified t”，没有证据时 “No version evidence found”。
- **E4 (P0)** 更新判定（与元数据比对）：0.0.0.0 视为占位符不算过期；只要任一新于元数据即 “up to date”；文件修改时间 ≥ 元数据 `LatestFileModifiedUtc` 也算 up to date；全部新于全部期望值才算 out of date。被禁用的模组不报更新。
- **E5 (P0)** 状态文案（逐字复刻）：Disabled — re-enable… / placeholder 提示 / Up to date: X 1.2 matches Y 1.2 / installed newer than live metadata / modified date matches / No comparable update data was found. / Out of date: 1.0 is below 1.3。
- **E6 (P0)** 禁用/启用：散装条目把该模组所有 DLL 在 `.dll` 与 `.dll.disabled` 间改名，目标已存在则报错 “Cannot rename 'X' because 'Y' already exists.”；活动档案条目更新目标的 `enabled` 及相关依赖状态。v2 在当前运行目录内只移动状态变化的单元，停用区位于 Plugins 外。没有停用副本时从 Store 校验补建。提交后在后台重扫一次。档案条目详情标注「档案内」。
- **E7 (P0)** 禁用态视觉：显示「已禁用」，降低名称强调，动作按钮显示 Enable。
- **E8 (P0)** 已安装页可搜索并按状态、来源筛选。普通行均可勾选，Shift 连选、全选当前结果、反选和清空选择。筛选变化时移除不可见的勾选。按实际可操作数展示启用、禁用、更新、移除。启停只提交一次，未变化的条目不部署。更新沿用原批量队列。移除前列明所选档案条目与路径，发现部署文件变更须再次确认，保留 Store 副本。受保护条目和 Bridge 不参加所选操作。全部操作单独列出。
- **E9 (P0)** 单项删除：散装条目按来源路径删除（目录或文件）；活动档案条目从档案移除并重新应用（解链，Store 副本保留）。
- **E10 (P0)** 三列布局：每列可从 8 种视图任选 —— Enabled Mods / Disabled Mods / Sharecode Requested Mods / Missing Dependencies / Update Available / Incompatibility / Known Bugs / Needs Attention；默认 启用 / 禁用 / 分享码请求。
- **E11 (P1)** 第三列（分享码）可手动隐藏/显示（开关持久化）；隐藏时网格第三列宽度归零。
- **E12 (P1)** 本地搜索框：匹配名称、GUID、依赖标签。
- **E13 (P1)** 「导入模组」单选本地 ZIP、7z、RAR 或 DLL，任务中心显示版本、目标与警告。确认后入库并部署到活动档案，必要时沿用 `Default` 回退。已安装或目标冲突时拒绝，取消只清理临时副本。Refresh 重扫并重新比对元数据。
- **E14 (P1)** 行内动作按上下文出现：Toggle（Enable/Disable）、DependencyActionLabel（Download / Open Download）、Ignore（依赖）、Out of date（打开 Nexus Files 页或来源页）、ShareCodeActionLabel（Open Download / Search Nexus）、Ignore（分享码）、Delete。
- **E15 (P1)** 未匹配元数据的模组：名称用文件名去扩展，版本取第一个未禁用 DLL，“Not listed in the community catalogue, so update status is not checked.”。
- **E16 (P2)** 版本证据缺失、GUID 缺失的模组仍要能显示与操作，不能因缺数据整页失败。
- **E17 (P1)** 匹配算法：DLL 名与元数据 `DllNames` 先去掉 `.dll`/`.dll.disabled` 后缀，再忽略大小写求交；优先“归一化名 == DLL 茎名”，其次 `DllNames` 只有一项的，最后按 `DllNames` 数量升序（避免同名不同模组串台，例如自带 CUCoreLib.dll 的模组）。活动档案条目带 `github:` source 时，先用清单显示名匹配元数据，并要求该元数据仍包含条目的 `match.dll`，避免整包被更小的候选抢走。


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

### G. 依赖 / 兼容 / 已知 bug 数据

- **G1 (P1)** 内嵌依赖目录 JSON：`{dependencies:[{mod, requires:[{name, guid?, minimumVersion, note, optional?}]}]}`；键名归一化（只留字母数字、小写）匹配，guid 命中优先于 name 命中，name/guid 至少一个非空。
- **G2 (P1)** 内嵌不兼容目录 JSON：`{incompatibilities:[{modA, modB, note}]}`，双向匹配。
- **G3 (P1)** 缺失依赖：只对启用中的模组计算；列在行内 “Missing: … Please install before launching.”；提供 Download / Open Download / Ignore（Ignore 持久化到设置）。行内标注只看已装模组；安装前门禁见 G7。
- **G4 (P1)** 冲突：“Incompatible with mod X”；已知 bug：“Known bug: …”。
- **G5 (P1)** 数据文件覆盖顺序：可执行文件旁 `Data/Catalogs/` > 内嵌资源 > 旧路径；按“文件变了才重载”缓存。
- **G6 (P2)** 社区兼容性规则解析器（`type|modA|modB|severity|message`，type ∈ conflict/bug/manual）：上游设置里仍保留缓存字段，但订阅源在 0.0.9 已移除。**建议不复刻**，除非要兼容旧配置。
- **G7 (P0)** 安装前依赖门禁：首次安装合并清单条目 `depends`、依赖目录与 staging DLL 的 `BepInDependency`；更新合并依赖目录与 staging DLL。optional 跳过，缺依赖或版本低于 `minimumVersion` 时阻断，不下载（staging 复查失败则清 staging）。staging 复查时，包内自带的 DLL 按文件名或插件 GUID 视为已提供。已知缺失项给一键安装，未知项给 Nexus 搜索，过旧项要求手动更新；自动安装只对清单里明确列出的缺失项，且必须由用户点按钮确认。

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

### Y. 模组浏览与 CUR（P1）

「模组浏览」默认展示 Thunderstore，可切到 Nexus。两平台共用搜索词，各自保留筛选、翻页和滚动位置。搜索在本机已加载的目录中异步匹配，不向平台发送搜索词。连续输入只显示最新查询的结果，等待期间保留上次结果，清空后立即恢复当前筛选下的目录。搜索失败可重试。安装状态可直接筛选，排序和视图在同一菜单分组选取。只有一页时，列表末尾只显示结果数。无匹配时可以一键清空搜索和当前平台的安装状态筛选。目录刷新或文档读取失败时先显示摘要，可展开技术详情。宽窗并排显示紧凑结果与详情，窄窗进入详情后可以回到原结果。方向键移动焦点，Enter 打开，Esc 返回。窗口过矮或过窄时工具栏和分页可随列表滚动，详情只固定返回按钮。Thunderstore 默认信息卡片，本页可切换大图网格或紧凑列表，按名称或作者排序，并筛选同源可更新包。窄窗详情在模组名右侧显示正方形包图标。详情分为说明、更新日志和依赖。Patina 主题下，同一行的相邻标签用短竖线分隔。CUR 自动加载轻量 [社区包目录](../core/cur/overview.md)，按包读取版本、来源、许可证和可展开 Markdown 描述，并在任务中心预览依赖后安装预构建 ZIP。测试期间社区索引仅提供 CuprumBridge。旧 GitHub 模组清单已移除；CUR 仍可从已核实的 GitHub Releases 下载发布物。

- **Y1 (P0)** 模组组侧栏依次提供「模组浏览」「CUR」「已安装」「模组档案」。清单缺失时在 CUR 显示清单路径。 CUR 与已安装使用统一的条目间距和操作区，已安装列表保留键盘操作、批量选择和详情展开。
- **Y2 (P0)** 列表：行内左侧显示名称、来源、本地版本和查询状态，右侧显示主要操作。其他来源操作及仓库入口在「更多」。CUR 版本在选中对应包时读取。
- **Y3 (P0)** 历史 GitHub 身份仍可用于只读识别；不联网刷新旧清单。
- **Y4 (P0)** 搜索与过滤：Nexus 匹配名称、作者和简介，Thunderstore 匹配完整包名和首版简介。两个平台都能按安装状态筛选，每页 50 项（`CATALOGUE_PAGE_SIZE`）。搜索词、筛选和页码只保存在内存里。
- **Y5 (P0)** 安装：CUR 和 Thunderstore 使用任务中心的来源专用预览；Nexus 沿用 `PackagePlan` 与现有授权流程。
- **Y6 (P0)** 更新：官方来源使用各自的版本和部署计划。旧 GitHub 模组不再通过旧源检查或更新，不自动改标为 Nexus。
- **Y7 (P1)** 空态：清单缺失、清单无条目、过滤后为空三种情况分开提示；只有清单缺失时显示路径小字。
- **Y8 (P1)** 语言：新增文案全部走 `nav.mods` / `nav.mod_browser` / `nav.cur` / `nav.breadcrumb` / `cur.*` / `remote.*` / `dependency.*` / `panel.dependencies`；界面不出现 sha256、staging、plan、文件数等实现词。
- **Y9 (P0)** Thunderstore 单包：模组浏览默认展示 Thunderstore，Nexus 可通过平台切换打开。结果以响应式卡片显示名称、作者、最多两行简介、安装状态和最新版本图标；图标以 1:1 图位完整显示，无图、离线未缓存或加载失败时使用同尺寸占位。可浏览 CU 社区分块目录、选精确版本，任一分块刷新失败时保留最后一次完整目录。详情按所选版本读取说明和更新日志，可重试，失败时仍可使用缓存中的版本与依赖。普通 Plugins 包在任务中心确认后入库，部署并保存账本后提交档案。待安装依赖由 Y10 处理。版本冲突、已有包或插件冲突，以及包含 loader、patchers、config 的包均阻止整包安装。来源限定的包身份独立于 DLL 的 GUID 和版本。
  `BepInEx-BepInExPack-5.4.2305` 由已安装的完整 Mono BepInEx 5 运行时满足，最低版本为 5.4.23.5。普通模组依赖仍要求当前档案启用精确版本。
- **Y10 (P0)** Thunderstore 依赖预览：准备安装时递归展开精确版本，以依赖优先的顺序在任务中心显示已满足、待安装和阻塞项。相同依赖只列一次，检测循环、目录缺项、版本冲突与档案内禁用或部署失效的条目。依赖全部满足时可沿用单包确认流程。无阻塞的新增包可一次确认安装。整组先暂存、入库，再按依赖顺序部署，最后提交活动档案。中断后任务中心可离线继续。档案记录直接选择与自动安装原因，并提示失去引用的自动依赖。CUCoreLib 与缓存的 Thunderstore 包内容一致时可直接复用。本地或 GitHub 部署的 DLL 若只匹配 GUID 和插件版本，须明确确认复用，确认绑定文件 SHA-256。
- **Y11 (P1)** CUR 进入页面时请求轻量目录；展开包才读取该包的版本索引，单个索引失败可就地重试，不影响浏览其他包。「刷新社区包」重新请求目录，失败时保留现有条目或读取上次成功的本地目录，各次快照的数据不混用。安装确认前必须在线复核。「帮助」可展开使用须知和贡献指南的简介，并在浏览器打开完整文档。 [CUR 页面](../app/pages/remote/overview.md)

- **Y12 (P0，0.1.0 发布门槛)** CUR 支持任意版本、精确版本和版本范围；同一依赖的比较项必须同时满足。预览和切档都复核包与宿主约束，实际安装版本保持精确。允许显式选择同源更高版本修复该包的宿主版本冲突，其他包和目标档案仍严格校验。Thunderstore 联合预览被已启用的 CUR 模组阻塞时，任务卡应区分宿主版本不兼容和目录缺包，显示所需范围与宿主匹配版本。见 [CUR 依赖](../core/cur/overview.md)。

当前接线：[模组浏览](../../crates/app/src/pages/mod_browser.rs)负责平台筛选和分页；[Thunderstore 入口](../../crates/app/src/app_state/remote/thunderstore.rs)在任务中心确认联合计划。CUR 和两个平台目录分别刷新。BepInEx 使用专用安装路径。 [部署与提交](../core/profiles/overview.md#部署与提交)

边界：只读清单，不在应用内编辑或抓取；不重托管模组、不伪造下载 URL；游戏进程检查、路径越界与目标已存在由 core 拒绝，界面只展示错误。

### Z. 内容库与档案（P1）

`Store` 保存各版本的不可变载荷，`Profiles/<name>.json` 记录部署清单。实际激活世代由 Plugins 入口决定。首次在「模组档案 → 接管现有模组」确认初始化，已有 Plugins 原目录保留。
- **Z1 (P0)** 档案列表：读 `ProfileStore::list()` 与 `active()`，逐行显示名称、当前标记和 `load(name).entries.len()`；启动时（`Ui::new` 之后）在 worker 里读一次，操作成功后自动刷新，另有「刷新」兜底，不做轮询。没有档案时显示说明与新建入口。
- **Z2 (P0)** 可以创建空白档案，或从已接管安装的活动档案复制条目。名称只允许 `[A-Za-z0-9._-]`，排除 `.` 和 `..`。同名覆盖需要确认，活动世代档案禁止覆盖。
- **Z3 (P0)** 应用：先调用 `plan_profile(name)` 生成操作列表，内联确认显示操作数并说明会改动 Plugins、游戏必须关闭。确认后在 worker 调用 `apply_confirmed_profile`，重算并逐项比对已确认的操作列表。范围变化时需要重新预览。预览与确认后的复核都会检查未托管目标占用，发现冲突时显示路径并停止部署；Plugins 顶层不属于部署的其它条目列在预览里，不阻塞部署。部署中途失败时显示已完成数、总数和原因，同路径替换失败会尝试恢复旧目标。部署与账本保存成功后提交激活标记，提交失败单独报告。
- **Z4 (P0)** 删除：二次确认；删除当前档案先 `set_active_profile(None)` 再 `profiles().remove(name)`。删除只删档案文件，不回滚已部署文件，确认文案写明这一点。
- **Z5 (P0)** 扫描迁移：预览现有散装模组、保留路径和跳过原因，不通过旧 GitHub 源重装。
- **Z6 (P0)** 执行迁移：游戏关闭后核对确认范围，保留现有文件与版本，构建独立运行快照。
- **Z7 (P1)** 语言与实现词：新增文案全部走 `nav.profiles` / `profiles.*`（en / zh-CN / ja），界面不出现 plan、staging、manifest 等实现词；破坏性操作的范围写在确认框里。
- **Z8 (P1)** 档案操作在 worker 中执行，UI 读取信号。档案切换验证完整快照并切换 Plugins 入口。BepInEx 本体和配置独立维护。Doorstop 切换前失败保留原选择，切换后历史标记清理失败仍报告成功并记录日志。下次切走前重试清理，仍失败则保留当前选择。
- **Z9 (P1)** 重命名：档案行内「重命名」展开输入框，预填原名；提交时 core 校验名称字符集、目标不存在与原名不变，成功后就地刷新列表。重命名不改变激活状态：激活档案改名后 `active.txt` 跟随新名，已部署文件不受影响；不做同名覆盖确认，目标重名直接报错。

当前接线：`crates/app/src/app_state/profiles.rs` 负责行模型、worker 与错误映射，`crates/app/src/pages/profiles.rs` 负责视图与内联确认。更新未迁移的散装模组时会备份旧件，再部署 Store 版本。整合包（CUPK1）、档案页的配置覆盖编辑及条目级编辑、迁移撤销和内容库删除入口仍未接入。 [档案与部署](../core/profiles/overview.md) · [迁移](../core/adopt/overview.md)

迁移先预览完整 Plugins，并保留原目录。切档不触碰 BepInEx 配置。路径越界、游戏运行中或范围变化会阻止执行。

Linux 和 Windows 本地 NTFS 使用同一世代流程。Windows 仍待 Steam 加载与实机中断验收。 [快照与验证边界](../core/profiles/generations.md)

Thunderstore 同源更新使用目录发布版本，更新前检查反向依赖并保留档案启停状态；不自动换源或降级。

Thunderstore 身份目录支持显式版本提供关系、冲突及受管来源迁移；浏览页在已知身份的唯一受管候选上提供切换来源按钮，确认前校验同路径单插件及等价版本。

Thunderstore 详情页提供实验性联合升级预览，使用 Resolvo 生成事务或冲突原因。Windows 和 Linux 可在设置向导或「模组档案 → 设置模组档案」创建并启用空档案，随后在任务中心确认联合执行。原始 Plugins 和加载器配置保留在原处。隔离模式下启停使用可恢复的增量事务，卸载及切档重新构建。单个受管模组的已知文件内容变化阻塞卸载时，原弹窗列出差异并提供显式再次确认；其他风险仍阻塞，旧运行目录保留，普通本地导入与 Nexus PackagePlan 已接线；同路径显式跨源迁移和 Bridge 更新已接入。Windows 仍待 Steam 加载及实机中断验收。

Thunderstore 浏览列表隐藏 `BepInEx-BepInExPack` 和 `Kesomannen-GaleModManager`，按完整包 ID 不区分大小写匹配；底层目录、依赖求解与 BepInEx 独立安装保持不变。

模组档案页提供“清理模组存储”。使用默认 Store 时，任务中心的「存储清理」卡分别列出未引用版本、历史运行目录内可从 Store 原样重建的文件、逻辑大小和检查的游戏目录。实际释放空间受写时复制等因素影响。用户确认后持锁复核。保护当前运行目录、每个安装下各档案的最近完整目录，以及历史快照和停用条目所引用的版本。待恢复事务阻止清理。

同一安装与档案内，重建保留配置、迁移的可写资源、Plugins 顶层新增的普通数据和模组目录内新增的数据。专属数据按模组 ID 和来源识别，卸载或停用后保留在扫描范围外。「模组档案 → 部署回滚」可浏览安装、卸载、升级和换源前的不同模组组合，预览差异后确认。仅启停不创建回滚点。恢复所选部署的模组版本及当时的启停状态，沿用当前数据。同名冲突、链接及包内原文件被改写时停止正常部署。
