# 待接入、候选与已移除功能

以下保留需求和讨论编号。实现状态与已实现的相邻功能见[功能索引](../FEATURES.md)和[路线图](../ROADMAP.md)。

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


- **V1 (P2)** 清单 schema 编辑器：Settings → Mod sources → Edit manifest 打开，表单与原始 JSON 双视图，切换视图前先校验；表单含 `repo`（`owner/name`）、`name`、`match.guid` / `match.dll` / `match.name`（均多值）、可选 `asset.include` / `asset.exclude` 与 `notes`，`id` 从 `repo` 派生并去重。保存前跑与运行时同一套校验（`schemaVersion`、`owner/name` 形状、`match` 至少一项、正则可编译），错误定位到条目与字段，只拒绝坏条目、不整表报废。结果写成草稿 `appdata/GithubSourcesDraft.json`（粘贴上限 1 MB），不写远端仓库、不写游戏目录；另给 Copy JSON / Save as… 导出，由人自己提 PR。删除条目与覆盖导入要确认，且只影响草稿。编辑器内可对已安装模组做一次只读试匹配，列出每个条目命中的 DLL/GUID（不发网络请求）。
- **V2 (P2)** Settings 的 Mod 源管理：设置页新增 MOD SOURCES 区块，列出 Nexus 目录（只读、常开）、GitHub 清单（开关 / URL / Last synced / Refresh now / Clear cache）、用户来源表（U8 落地前显示为未配置）；顶部只读显示当前生效的优先级顺序，本版不做拖拽排序。关掉清单只影响解析、不删缓存；URL 必须 https，否则就地拒绝且不保存；写入只碰设置与缓存，不碰游戏目录。

### T. 明确不复刻

- 自更新（0.0.8-pre.6 起移除，改用 Nexus 分发）——若需要，另立 ADR。
- 应用内卸载器（0.0.8-pre.5 加、0.0.9-pre.1 移除）。
- 外部 Developer Console（监视 LocalAppData 执行外部指令）与 `CH Uninstaller.cmd`。
- Supabase 公告、匿名 UUID 安装 ID、活跃安装统计。
- 旧 WPF Hub / Setup Wizard / HubContent.json 订阅源。
