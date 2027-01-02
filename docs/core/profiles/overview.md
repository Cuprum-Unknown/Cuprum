# 模组档案与部署

[整合包](cupkg.md)只复用档案声明、内容库验证和 v2 发布流程；跨库交换不用档案 ID 或部署路径。

## 档案 v2 与独立运行目录

`Profiles-v2.json` 记录 `schemaVersion: 2`、按稳定 ID 索引的 `profiles` 和 `installations`。档案记录名称及模组版本、启停、来源和依赖。改名修改名称字段。每条安装记录绑定游戏目录。活动档案从该安装的 `doorstop_config.ini` 目标与对应运行目录清单读取。没有全局激活标记。安装的运行副本发布至应用数据下的 `Runtimes/<installationId>/<runtimeId>`。新目录使用 `i-<16 位十六进制>` 和 `r-<16 位十六进制>`。已发布目录保留原 ID。

档案与运行清单的可选 `acceptedMismatches` 保存已确认的直接依赖冲突，每项记录依赖方来源、原始要求、提供方来源和实际版本。空集合省略，旧记录缺省为空。启停不撤销确认。移除任一方、换源、要求或实际版本改变、冲突消失时清除相应记录。整合包不携带确认。

档案与 `ProfileV2` 的可选 `devMods`（`Vec<DevModEntry>`，空集合省略，不升 `schemaVersion`）记录按档案独立管理的开发者模组目标名、启用状态与目录标记，对应可写文件存于 `<appdata>/DevMods/<profileId>/`（不写入也不硬链接 `Store/`）。删除档案时同步清理对应的 `DevMods/<profileId>/`。`.cupkg` 导出仅包含 `entries[]`，若档案存在 `devMods` 则在预览中提示但不阻断导出。

## 部署与提交

安装预览、运行目录构建、停用项定位和清单校验共用[部署目录映射](../../../crates/core/src/profiles/deployment/directories.rs)。[内置表](../../../crates/core/src/profiles/deployment/thunderstore_directories.json)只改变 Plugins 下的单层目录名，保留 Store、档案和依赖身份；CUR v3 配方也可在 Store 清单中声明单段安全 `plugin_directory` 覆盖目录名，`metapack` 条目不生成磁盘插件单元，仅参与依赖求解与档案记录。单 DLL 保留文件名。若目标与其他部署单元或未托管目录重名（忽略大小写），部署停止，保留原文件。

[部署协调器](../../../crates/core/src/hub/deployment_transaction/runtime.rs)统一编排 v2 构建、校验、发布和选择；档案目录负责档案与选择记录的读写。切档、单包与整合包共用部署事务锁，磁盘锁文件为 `deployment.lock`。

v2 在本次独占的运行暂存目录中直接创建 Plugins，复用世代部署的 Store 校验、目标布局与载荷物化逻辑：普通受管模组除 `.cfg`/`.ini`/`.json`/`.toml`/`.xml`/`.txt` 继续独立复制外，其余文件同卷优先从 Store 建立只读硬链接（跨卷或不支持时回退复制）；`BepInEx/core`、`BepInEx/config`、`legacy:preserved-directory` 与继承的用户数据始终独立复制。随后将 `profile.dev_mods` 中已启用的条目从 `<appdata>/DevMods/<profileId>/` 以**可写独立副本**叠加复制到 `plugins/`（目标已存在时先移除原目标再写入，绝不原地写穿 Store 只读硬链接），并在运行清单 `Generation.devTargets` 中记录目标名。`dev_mods` 不进入 `CandidateUniverse`（Resolvo），不参与严格依赖或冲突求解；运行校验、增量启停与卸载漂移检查对属于 `devTargets`（或被其覆盖）的目标仅核对路径安全（拒绝符号链接穿越），跳过内容摘要与漂移阻断，其余未受影响的托管单元保持原有严格校验。暂存目录内的普通文件复制不再逐文件 `fsync`，由清单与 Doorstop 的原子替换及目录同步保证发布一致性。已在同次持锁事务内验证的活动运行副本不重复全量哈希；暂存区最终校验对刚经 Store 验证并建立只读同 inode 硬链接的受管文件复用 inode 一致性校验，继续对独立复制文件做摘要校验，并保持结构、GUID、依赖和取消检查。从上一代继承的 `legacy:preserved-directory` 直接从上一代复制，不先从 Store 预拷再删。活动副本、Store 和待发布副本分别验证，失败时仅清理本次暂存。不再读取旧式独立世代、旧活动标记或旧联合事务。

发布和选用是两个操作。选用前检查副本存在并属于该档案，随后原子写入 Doorstop 配置。首次切换在游戏目录保留 `doorstop_config.ini.cuprum-original`。切档时若目标档案已有最新的未精简完整运行目录，且档案条目、已确认依赖冲突、Store 载荷、CUR 多目标文件和游戏根 `BepInEx/core` 完全一致并通过完整性、依赖与未托管项检查，直接复用该运行目录切换 Doorstop；否则按既有流程重建。同档案新建运行目录并在 Doorstop 提交成功后，会在同一部署锁内单遍自动精简被取代的上一代目录中可重建的 Store 插件副本（同 inode 硬链接直接核对后移除，独立副本核对摘要后移除）与 `game/BepInEx/core/`（保留回滚清单、配置与用户数据；精简失败仅记日志，留待手动存储清理重试，不影响已提交切换）。桌面回滚使用历史模组快照和当前配置重新构建，其他安装的选择独立保存。v2 写入原子替换整份文件，写入之间由文件锁串行化。读取拒绝其他版本及无法识别的字段。桌面应用使用 v2 构建、切档和更新。活动档案的模组清单以所选运行目录的快照为准。

`Hub::preview_restore_native_launch` 与 `Hub::restore_native_launch` 提供停用档案托管、还原原生启动的能力：持 `deployment.lock` 与 `.cuprum-doorstop.lock`，校验游戏未运行、无待恢复事务（`Toggle-v2.json`、`Localization-pending.json`）且当前 Doorstop 确由 Cuprum 托管；若 `doorstop_config.ini.cuprum-original` 存在且为普通非符号链接文件，则原子写回 `doorstop_config.ini` 并删除备份，否则仅将 `[General]` 的 `target_assembly` 改回 `BepInEx\core\BepInEx.Preloader.dll`（UTF-16 LE BOM 原子写回），最后清理锁文件。还原不删除任何档案、Store、`DevMods` 或游戏目录文件，后续再次激活档案即可恢复托管。

Windows/Linux 设置向导首次启用档案时，确认后可创建独立的空档案并切换 Doorstop，也可经原生只读迁移预览（`Hub::apply_native_migration`）显式导入原生 `BepInEx/plugins` 与可选的 `BepInEx/config`。名称按当前 v2 档案目录忽略 ASCII 大小写避让；空档案路径不读取旧档案条目、不导入原 Plugins/config/patchers，新运行目录只使用游戏的 BepInEx 核心和默认配置。只读迁移路径扫描原生 `BepInEx/plugins` 的顶层 `.dll`、`.dll.disabled` 与模组子目录（跳过符号链接与不安全路径），提取 PE GUID、版本与 SHA-256 并分层识别身份：Strong（命中 `package_identities.json` 或 Store 已有 TS/CUR）默认建议迁移、Candidate（归一化名/DLL 茎名/`UniversalMetadataCache` 唯一命中，CUR 优先）默认本地导入且可勾选切换、None 按 `local:` 导入；选择迁移到 CUR/TS 的项走正规联合安装事务（不给本地 DLL 贴牌），选择本地导入的项经 staging 校验后以 `local:` 入库 Store v2 并单次事务部署（保留 `.disabled`）。勾选配置迁移时，新建档案将原生 `BepInEx/config` 只读复制到新运行目录（保留必要 `BepInEx.cfg` 项），导入已有档案默认仅补全缺失配置而不静默覆盖已有同名配置；原游戏目录 `BepInEx/plugins` 与 `BepInEx/config` 全程只读零改动。预览不写盘；游戏运行、存在待恢复事务、目标安装、启动配置或预览名称变化时停止。切换失败时撤回本次新建的档案，保留原有档案与文件。CUR 条目携带可选的 `cur` 关系字段，切换和启停继续验证已安装包的依赖和冲突。

单个受管模组卸载时，如果只有目标模组的已知普通文件内容发生变化，可显示差异并再次确认。确认绑定活动运行目录、档案和实际差异，切换前复核；仍拒绝其他模组漂移、结构或路径异常及游戏运行。新运行目录不含目标模组，旧运行目录和 Store 不改写。

### 切换失败与恢复

Hub 在部署锁内依次检查翻译记录和 Toggle-v2.json。恢复失败保留记录并阻止后续部署。旧 Joint-deployment.json 不触发恢复。

Doorstop 配置原子替换成功即提交。当前目标已匹配时也视为选用成功。提交前的复核或写入失败会保留原选择。提交后清理新副本的 `unselected` 标记失败时，Hub 记录日志，仍将切换报告为成功。重启后以 Doorstop 为准，历史枚举仍纳入带标记的活动副本。下次切走前在 Doorstop 锁内重试清理旧副本标记，失败时阻止本次切换，以免旧副本被误判为从未使用。

## 增量启停与可写数据

同档案只改启停时复用所选运行目录，受管单元在 Plugins 和运行根的 `disabled/<身份摘要>` 之间按需移动。首次启用没有停用副本时从 Store 补建。摘要取模组 ID 与来源，不含版本。启停只对变动单元做完整内容校验，未变动单元复用运行清单，仍核对 Store 清单、运行目录结构和 DLL GUID。未变动文件的内容损坏可能到下次完整校验才发现。恢复仍完整校验。启停只保存事务期间的恢复记录，不生成回滚点。部署回滚按模组 ID、来源和版本识别历史组合，忽略纯启停、排序和改名。相同组合只显示最近一次。回滚取所选组合当时的启停状态，沿用当前档案名称和可写数据。启动与写入遇到应用数据根的 Toggle-v2.json 时先恢复或阻止操作。部署锁和 Doorstop 锁下检查进程、清单、目标与依赖，原子替换 deployment.json 提交。中断时按已提交清单恢复方向；内容改变、两端同时存在、同时缺失或档案不符均保留现场。外部 Steam 不受应用锁约束。

重建只继承同安装同档案的上一个已选运行目录。顶层普通数据按档案继承，受管目录中新增数据按身份继承；缺席模组的数据移到扫描树外的 mod-data，回归时恢复。迁移资源目录以当前内容为准。保留配置和空目录，拒绝链接、特殊文件、危险路径及忽略大小写的占用冲突。额外 DLL 不自动部署，包内原文件必须继续匹配清单。构建后尚未选用的目录不自动成为数据来源。精简历史只通过 Store 重建，不直接选用。

手工验证使用 `cargo run --locked -p cuprum-core --example profile_catalog -- <app-data> <命令> …`。使用 `create <名称>` 和 `register <游戏目录>` 取得档案 ID 与安装 ID。用 `entries <档案 ID> <模组清单 JSON>` 设置模组条目，再用 `build <安装 ID> <档案 ID> <Store> [配置来源运行目录 ID]` 构建。用 `select <安装 ID> <档案 ID> <运行目录 ID>` 保存选择，`selected <安装 ID>` 查看原游戏 EXE 与档案预加载器路径，`list` 查看状态。构建或选用均不会启动游戏。`launch <安装 ID>` 经 Steam 常规入口启动。
