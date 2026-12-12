# 独立插件部署快照

`GenerationStore` 在已选游戏安装的 `BepInEx/.cuprum-deployments` 下构建部署。每代包含独立的 `plugins` 副本和 `generation.json`，清单记录稳定档案 ID、档案内容、目标名和 Store 文件摘要。已有档案首次用于构建时补写 ID，改名沿用。构建前验证 Store 载荷，发布前验证副本、文件名冲突及可识别的 BepInEx GUID。切回旧代前重新校验实际文件。

激活从 `BepInEx/plugins` 的链接目标读取。目录切换由游戏安装内的文件锁串行化，并在切换前复核预览、快照及游戏进程。Unix 替换目录符号链接。Windows 本地 NTFS 试用用 Cuprum 管理的 junction 切换目录，先在「模组档案」明确确认接管现有模组。正式开放前还需经 Steam 启动及中断恢复的实机验证。

首代迁移先保留旧 Plugins，后切换入口。中断时可将原件恢复到 Plugins，留存的原件和旧代由后续经确认的流程处理。首次迁移可采用现存散装文件、资源目录和 Bridge，无需重新下载。Linux 和 Windows 都须先确认接管或初始化，之后才能应用联合升级。只有完整旧目录与受管快照一致才迁移，原目录保留在 `BepInEx/.cuprum-deployments/legacy-plugins`。启停、卸载、切档及 Thunderstore 正常安装/更新入口在隔离模式下使用世代事务；普通本地导入与 GitHub/Nexus PackagePlan 同样可进入世代事务；同路径、显式身份等价的跨源迁移及 Bridge 安装也使用世代事务。事务记录绑定游戏、Store、前后档案与世代 ID，切换中断按实际链接恢复，未知状态拒绝自动修复。档案激活标记是兼容投影。旧 Links.json 仅用于存量数据读取及内容库引用检查。共享的 loader、patchers、可写配置和存档继续位于现有目录。

首次迁移的独立预览绑定原档案、游戏路径、Store 与旧 Plugins 文件摘要；确认后导入可无损映射的散装单 DLL、插件目录和 Bridge，构建与原目录完全一致的首代，再使用同一恢复记录切换。未知安全路径的普通文件与目录原样作为保留载荷入库，单独禁用文件保持原路径；空目录也记录在可选 directories 清单。无法无损映射的路径、符号链接、冲突及漂移均阻止切换，原件保留。Bridge 与无插件 DLL 的资源目录、非 DLL 散装文件排除于普通批量启停和删除。旧式独立世代仍严格校验插件目录。v2 允许新增普通数据，已登记文件被改写时拒绝自动覆盖。通用协调器位于 Hub 的 deployment_transaction 模块。

部署校验以 `generation.json` 的单元为基准。Plugins 顶层不属于清单、且不与本次计划目标同名的条目视为未管理内容，包括模组运行期自行写入的文件和目录。v2 事务预览使用所选运行目录的 `deployment.json` 与 `Generation::unmanaged` 列出这些条目。重建时保留安全的普通数据，拒绝名称冲突、链接和异常路径。启停只移动变化的单元，回滚点、运行数据与精简规则见[档案 v2](overview.md)。

可写资源首版仅识别首次迁移标记为 legacy:preserved-directory（无插件 DLL）的目录。首代按原目录建副本。之后在游戏关闭时将活动资源无损复制到按档案 ID 隔离的 mutable 目录，新世代在 Linux 用目录符号链接、在 Windows 用 junction 指向该目录。停用、切档和回滚不回退用户数据；未知包内修改仍拒绝覆盖。资源目录禁止符号链接、DLL 和特殊文件，冲突或旧副本不一致时报错保留。

## 独立运行目录原型

使用 `cargo run --locked -p cuprum-core --example runtime_image -- <游戏目录> <应用数据目录> <档案名> <Store 目录> <已存在的输出目录>` 构建可丢弃的运行目录。输出包含独立游戏文件、BepInEx 核心、校验后的 Plugins 和部署清单。基础游戏的 Plugins、配置、patchers 和历史世代不参与复制。原型使用普通副本，拒绝输出到原游戏和 Store 内。构建失败只清理本次暂存，现有启动入口保持原样。原型为每份副本生成独立的 BepInEx 配置，设置 `HideManagerGameObject = true`，使 Bridge 在加载场景后可以处理握手。patchers 初始为空。用同一安装的输出目录构建下一代时，可以在命令末尾加上 `--from-runtime <上一代目录名>`。先关闭游戏，再从上一代复制 `BepInEx/config`。来源必须是已发布的运行目录，且清单中的档案 ID 必须一致，允许档案改名和模组版本变化。配置树内的链接会让构建中止，旧副本仍可使用。插件内的新增数据遵循 v2 的继承规则。游戏存档不在此流程内。
