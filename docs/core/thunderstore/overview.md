# Thunderstore

Thunderstore 以完整的 `namespace-name` 标识包。同名不触发替换或迁移，部署检查插件 BepInEx GUID 冲突。浏览默认隐藏 `is_deprecated = true` 的包，可勾选显示。已安装页对弃用包独立显示警告，禁用和移除仍可用。弃用状态不影响依赖解析。 旧缓存没有该字段时先按未标记处理，刷新后更新。

已安装列表在一次扫描内共享一次轻量部署校验（核对活动运行目录清单、目录结构、非链接普通文件与文件大小），校验失败的已启用项仍显示未知状态；变更事务、切档、回滚与存储清理继续执行完整内容校验。Hub 按文件元数据在内存中缓存已解析的 `Cache/Thunderstore/packages.json`，避免重复读取解析整表 JSON。联合安装的版本例外见[事务规则](../transactions/overview.md)，「查找兼容版本」仍只接受严格解。

模组浏览的 Thunderstore 页签使用 Thunderstore 的 Casualties: Unknown 社区 v1 `package-listing-index`。索引列出 gzip JSON 分块的地址。客户端校验 HTTPS、已知 Thunderstore 域名与 `blob-storage/sha256` 对象目录。对象名以 SHA-256 开头、以 `.blob` 结尾，中间的存储后缀可变。非法地址只报告块序号、域名及原因。核心沿用现有 HTTP 限时、限量和下载进度，并限制分块数量和解压大小。

目录存于应用数据目录 `Cache/Thunderstore/packages.json`。分块全部读取、合并并通过校验后，才原子替换旧缓存。已有整表 JSON 缓存可继续离线浏览，安装需要获取选中版本的 ZIP。

版本可包含可选的 `icon`；旧目录缓存缺少此字段时仍可读取。浏览页仅请求当前结果页各包的最新版本图标，复用 `IconCache`。图标请求不发送凭据、不跟随重定向，限于 Thunderstore CDN 的 `/live/repository/icons/` 下的 PNG 地址，响应上限 2 MiB。图标失败不影响目录或安装。

详情按目录中的命名空间、包名和精确版本匿名请求 Thunderstore 的 `/api/experimental/package/.../{readme,changelog}/`，重定向限于 `thunderstore.io`。独立读取每份 JSON，响应上限 512 KiB；空文档或 404 显示为未提供。应用只在需要时读取，并在内存缓存最近 24 次不同文档查询。README 与更新日志仅显示 Markdown 文本，关闭 HTML、可点击链接和远程图像。详情请求失败保留目录、版本选择与安装入口，失败项可手动重试。

来源记录为 `thunderstore:<namespace>-<name>`。Store 在现有目录模型内使用小写、来源限定的 `thunderstore.<namespace>-<name>` ID，版本取发布版本。包身份、插件 GUID 和 DLL 版本分别处理。

## `.cupkg` 锁定版本暂存

[整合包适配器](../../../crates/core/src/hub/thunderstore/cupkg.rs)按区分大小写的完整包名和精确版本查找发布记录。导出使用本机缓存，在线补齐使用本次请求的目录快照。两者按忽略顺序、保留重复次数的方式比较依赖。只有导出能补齐缺项，在线补齐遇到任何差异都在下载 ZIP 前拒绝，报告缺少和多出的声明。

Hub 的在线补齐适配器从官方 Casualties: Unknown 社区目录匹配大小写一致的 `thunderstore:<namespace>-<name>` 和精确版本，并要求目录依赖与锁定声明匹配，不使用整合包 URL、不升级也不递归下载依赖。目录、分块及归档请求沿用 Thunderstore 的 HTTPS 域和逐跳检查：`thunderstore.io`、`old.thunderstore.io`、`gcdn.thunderstore.io`、`cdn.thunderstore.io`、`ccdn.thunderstore.io`。请求不携带凭据、不使用代理。

ZIP 下载要求实际大小与目录一致，沿用安全解包、根清单与目录的名称、版本和依赖匹配，以及常规 Plugins 载荷选择。一次补齐复用同一份内存目录快照，不写浏览缓存。下载和解包只使用调用方提供的临时目录；只向调用方的临时 Store 导入，返回 Store ID，不部署或改档案。

## 安装

安装支持普通 Plugins 载荷。根目录 DLL 可携带同名资源子目录，也可携带不同名的纯数据目录，例如 `Custom Structures.dll` 旁的 `Structures/*.ms2.json` 和 `Structures/*.txt`。Cuprum 保留包内相对路径，默认在 `Plugins/<mod_id>` 中一并部署、启停和移除。不同名目录只接受[载荷检查](../../../crates/core/src/hub/thunderstore.rs)列明的文本、图像、音频和 Unity 资源扩展名。任一文件类型未知、混入可执行文件或脚本、包含加载器保留目录或混用 Plugins 布局均拒绝整包。整合包在线补齐使用同一规则。

需要固定资源路径的包由[部署目录映射表](../../../crates/core/src/profiles/deployment/thunderstore_directories.json)单独适配。每项填写完整的 `package`（作者-包名）与单层 `directory`，随构建嵌入。只有 Thunderstore 来源和 Store ID 同时匹配的目录载荷才使用映射。`Jimmyking-Custom_Structures` 使用 `Plugins/CustomStructures/Structures/` 存放资源，以符合 1.4.0 的查找路径。已有的顶层 `Plugins/Structures/` 可能被该模组优先读取，Cuprum 不合并这两处数据。

与根 DLL 同名且具有 .NET 编译器文档结构的 XML 文档不参与部署，以保持单 DLL 的部署路径；任意 XML 配置不自动丢弃。根清单须与目录中的版本及依赖一致。包身份或插件冲突、无法满足依赖且不符合[版本例外](../transactions/overview.md)，以及无法映射到 Plugins 的载荷都会阻止安装。

`BepInEx-BepInExPack-5.4.2305` 由游戏目录里的运行时满足。此包对应 BepInEx 5.4.23.5，要求完整的 Mono BepInEx 5，按 DLL 的四段装配版本判断是否达到下限。准备与确认安装时都会重新检测，BepInEx 本体继续由独立入口管理。[Thunderstore 的版本说明](https://thunderstore.io/c/casualties-unknown/p/BepInEx/BepInExPack/v/5.4.2305)。

准备下载前，`preview_thunderstore_transaction` 读取目录快照和当前档案，仅对请求包及当前档案可达依赖集合检查外部提供者，通过统一求解器解析精确版本与依赖。本地提供者检查只为求解和安装复核提供证据。无解时任务中心展示版本要求和冲突点。解析阶段检测到的互斥来自候选约束，归档展开后发现的重复插件来自实际 GUID 证据。确认后复核求解计划及归档，构建并验证完整运行快照后才切换部署。用户取消、过期预览、刷新目录失败各有对应状态。
约定来源：[Thunderstore 服务端](https://github.com/thunderstore-io/Thunderstore) · [包格式](https://wiki.thunderstore.io/mods/creating-a-package) · [BepInEx 目录](https://wiki.thunderstore.io/mods/packaging-your-mods)。

模组浏览默认展示 Thunderstore，页内可切换到 Nexus。Cuprum 可把已部署的 CUCoreLib 识别为 `Jimmyking-CUCoreLib` 的本地提供者。匹配使用 DLL 中的 BepInEx GUID `net.cucorelib` 与插件版本，其中上游源码的 `1.1` 对应包版本 `1.1.0`。若 Store 已有同版本 Thunderstore 包，Cuprum 先校验 Store，再按完整部署文件清单和 SHA-256 比对本地内容。一致时可直接复用。仅 GUID 与插件版本吻合时，任务中心显示候选版本和路径，玩家须明确确认复用。确认绑定本次计划中的 DLL SHA-256。旧版中断记录里的本地路径须在续装时重新确认。版本不一致、无法确认身份或部署、以及同时检测到多个启用候选时报告路径。确认与续装时重新检查。

同源更新按发布版本比较，经任务中心确认联合计划。更新前复核原部署及反向精确依赖，保留原 Store 版本、启停和自动安装标记。插件依赖读取 DLL 的 BepInEx 版本。

其他包在 Store 存在对应来源及精确版本时，可通过完整载荷比对识别已部署的等价提供者；同名文件不能单独作为证据，多个一致候选也拒绝自动选择。未缓存、未建立显式映射的跨源依赖仍不能自动复用。

第二轮将跨源 GUID 与版本规则移入独立身份目录。无明确 provides 时只有完整载荷一致可验证复用；匹配 GUID 和显式版本仍须用户确认。

身份目录允许对已知包声明双向 conflicts，安装和多包 staging 复核启用的插件实际 GUID 及来源包身份。显式迁移入口仅允许单 DLL、活动档案中唯一启用的受管来源、replaces 授权、GUID 与选中版本 provides 一致、相同部署路径。任务中心展示原来源、版本、路径和新来源，确认时重新验证旧档案条目，保留旧 Store 版本。其他布局、散装包和未知版本不自动迁移。

已登记的 GitHub / Nexus aliases 在准备及应用时同样检查预期 GUID 与身份冲突；未登记来源不从名称推断身份。

联合预览绑定游戏 Plugins、Store 与精确请求。首次接管完成后可应用，切换后仍可查看和恢复已验证快照。显式同路径跨源迁移同样提交世代事务。
