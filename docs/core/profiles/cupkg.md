# cupkg 载荷与档案交换

## 内部载荷

[载荷模型](../../../crates/core/src/profiles/cupkg/payload.rs)用 `PackageKind` 枚举区分不同包形态，共用来源、版本、清单摘要与 Store 复核：

- `Mod { plugin }`：含 `.dll` 的插件包，插件名取按相对路径排序的首个 `.dll`。
- `Payload { entry }`：无 `.dll` 但包含已校验文件的包（如 Bark 纯脚本 `.lua`/`.js` 模组、CUR `assets`、CUR `localization`、本地非 DLL 载荷）；`entry` 优先取按相对路径排序的首个 `.lua`/`.js`，否则取首个文件相对路径。
- `Metapack`：CUR 元包，无 Store 文件载荷（`sha256` 为空，仅携带依赖与 CUR 关系）。
- `Localization { file }`：仅用于本机手工译本暂存与 `.cupkg` 顶层 `localizations` 附件分组（单个本地根 `.json`，校验文件名、UTF-8 与 JSON 语法，保留原始字节，不进入 `entries[]`）。

[本地暂存与入库](../../../crates/core/src/hub/cupkg/payload.rs)复用容器的路径和容量限制。确认前只写临时 Store，提交前复核来源、类型、布局元数据（`layout_version`、`plugin_directory`）和摘要，入库时透传 Store v2 布局信息；已有版本只允许复用相同内容。

## .cupkg v3（破坏性升级，不再兼容 v1/v2）

`.cupkg` 清单统一使用 `format: 3`，明确拒绝 `format != 3` 及任何未知字段或未知 `kind`。

导出沿用档案部署的资源分类，仅排除迁移时标记为 `legacy:preserved-directory` 的本机目录（列入 `excluded_resources`）。先过滤再编号，保证预览、内嵌授权和 ZIP 载荷序号一致。确认时仍核对完整档案。CUR 翻译、CUR `assets`、CUR `metapack` 以及无 `.dll` 的纯脚本模组均正常进入 `entries[]` 锁定；缺失载荷或不受支持的来源仍阻止导出。

导出 Thunderstore 条目时，用[本机目录](../thunderstore/overview.md)的精确版本核对依赖。缺失的声明只补到导出清单，保留原档案和 Store，不追加模组、不改变版本。缓存不可用、找不到精确版本、档案多报依赖或版本冲突时停止导出。预览和确认各读一次目录，确认时重新生成的清单摘要必须与预览一致。

[Hub 用例](../../../crates/core/src/hub/cupkg.rs)从桌面档案快照导出，独立于 CUPK1 分享码和普通 CUR 发布。普通 `.cupkg` 一律使用[固实容器](cupkg-archive.md)，无内嵌时只含 `manifest.json`。纯 JSON 是 CUR 元包与 Secret Gist 云备份的发布清单格式，不包含二进制；是否为无内嵌且无手工译本附件的 v3 JSON 对象由整合包模块校验，CUR 负责索引、撤销与原始字节摘要。普通导入也兼容直接读取裸 v3 JSON 清单（如 Gist 恢复）。不打包设置、凭据、运行时数据、链接、下载地址或游戏路径。外部文件可能包含可执行代码；摘要保证内容匹配，不证明作者可信。

- 清单含 `format: 3`、`game: "CasualtiesUnknown"`、`bepinex: 5 | 6`、`name`、`entries` 以及可选非空 `localizations` 附件分组。每条 `entries[]` 记录 `source`、`version`、`enabled`、`automatic`、`dependencies`、`cur`、`sha256`（`metapack` 为空并省略）、`embedded`、可选 `directories` / `no_plugin_unit` / `layout_version` / `plugin_directory` 及嵌套 `payload`（带 `kind` 标签的 `mod` / `payload` / `metapack`）。上限为 1024 项，清单最多 2 MiB。摘要输入是紧凑 JSON `[files, directories]`，两表分别按相对路径排序，文件记录字段顺序为 `path, sha256, len`，无目录时使用空数组。
- 先匹配本机 Store 中同来源、同版本、同类型、同布局元数据、同摘要的已验证载荷（`metapack` 无需 Store 载荷）。内嵌只接受 `local` 且非 `metapack`，按条目下标对应文件；以独立暂存区预检（临时 Store 与本机 Store 按条目选择，复用世代暂存、路径和 GUID 校验），确认时才加入 Store。元包索引只指向纯 v3 清单，确认时重读版本、撤销和摘要。只有缺失的 CUR 和 Thunderstore 锁定版本可在线补齐。预览不联网，列出可能访问的 HTTPS 主机（仅在缺少 CUR 包且已开启 GH-Proxy 时包含 `gh-proxy.org`，主机变化后须重新确认）；确认后按现有可信来源查找精确版本，逐跳约束重定向，在临时 Store 核对摘要，再对完整目标档案做部署预检。Nexus、旧 GitHub 和手动项均不联网；清单不能提供下载地址。
- 需要已接管的 v2 游戏环境。拒绝重名、依赖缺失、重复 GUID、路径冲突、游戏运行和过期预览。预览不写档案或启动选择；确认后先在临时区下载，再持共享部署锁重新核对计划，最后创建独立档案并经 v2 发布。Doorstop 提交成功并释放部署锁后，自动对档案中启用的 CUR 翻译条目执行原地安装/更新。Doorstop 提交前失败保留原选择，若已新建档案则尝试撤回，已验证的不可变 Store 缓存可保留。

## 可选手工译本附件（`localizations`）

仅在导出时明确授权附带**本机手工导入**的第三方译本才写入非空 `localizations` 分组（已由当前档案 CUR 翻译条目覆盖的受管译本不重复列出）。每项为原始 `file` 与载荷清单 `sha256`，必须内嵌一个本地根 JSON，容器下标紧接全部模组，条数与体积共用原预算。导出逐项确认分发权；导入预览校验全部附件，档案发布成功后可跳过或逐份预览安装，不回滚已发布档案。
