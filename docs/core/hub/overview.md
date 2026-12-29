# Hub

CUR 和 Thunderstore 联合安装在确认后重新求解并比较完整计划，发布前仅接受已确认的[模组版本差异](../transactions/overview.md)。启停、移除和切档复核档案保存的直接依赖例外。启用引入新的版本差异时先返回确认计划，确认时在锁内复核当前运行副本、档案、启用范围与差异，仍检查缺失依赖、宿主与协议、文件及 GUID。

[整合包](../profiles/cupkg.md)由 Hub 读写本地文件、匹配内容库，确认后将 CUR／Thunderstore 缺项下载至临时 Store，再持锁复核并发布新档案；普通 CUR 包不经过元包入口。显式升级可修复旧包的宿主约束，预检范围与完整目标校验见 [CUR 部署规则](../cur/overview.md#发布与部署规则)。

`Hub` 持有设置、缓存目录、部署状态和游戏联动服务。启动时加载本地状态、开启日志并创建服务。后台任务和界面快照由 app 管理。 [应用入口](../../app/overview.md)

| 改动 | 源码入口 |
| --- | --- |
| 游戏目录、设置、路径和启动 | [Hub](../../../crates/core/src/hub.rs) |
| 本地模组、托管归属、启停与删除 | [本地模组](../../../crates/core/src/hub/local_mods.rs) |
| 包计划、依赖检查和确认部署 | [包计划](../../../crates/core/src/hub/package_plan.rs) · [部署约束](../profiles/overview.md#部署与提交) |
| 档案初始化和应用 | [新建并启用空档案](../../../crates/core/src/hub/deployment_transaction/setup.rs) · [档案应用](../../../crates/core/src/hub/profile_deployment.rs) |
| 共享部署锁与发布 | [部署协调](../../../crates/core/src/hub/deployment_transaction.rs) · [v2 发布与激活](../../../crates/core/src/hub/deployment_transaction/runtime.rs) |
| BepInEx 安装和修复 | [BepInEx](../../../crates/core/src/hub/bepinex.rs) |
| 目录刷新与来源偏好 | [目录](../../../crates/core/src/hub/catalogues.rs) |
| CUR 目录、分包读取、确认复核 | [注册表服务](../../../crates/core/src/hub/cur/registry.rs) · [事务](../../../crates/core/src/hub/cur.rs) |
| Nexus 浏览器跳转与 GitHub Gist 云备份 | [Nexus](../../../crates/core/src/hub/nexus.rs) · [GitHub Gist](../../../crates/core/src/hub/github_gist.rs) |
| Thunderstore 精确版本、依赖与续装 | [Thunderstore](../../../crates/core/src/hub/thunderstore.rs) |
| 房间与游戏桥状态 | [联机](../../../crates/core/src/hub/multiplayer.rs) · [桥宿主](../../../crates/core/src/hub/bridge_host.rs) |

## 调用边界

导出计划保留原档案用于确认复核，通过 `excluded_resources` 向预览提供排除的迁移资源目录名；译本附件从筛选后的模组总数起编号，模组的授权序号保持不变。

导出时仅对 Thunderstore 条目复核本机目录并补齐清单缺项。目录版本不可用或声明冲突时，Hub 向应用返回包名和版本，依赖冲突还包含两侧的差异。在线补齐保留严格匹配。

cupkg 的[载荷暂存与入库](../../../crates/core/src/hub/cupkg/payload.rs)共用于本地模组与 JSON 翻译。v1 和 v2 只有通过模组校验的条目可进入档案创建和激活流程。第三方译本由用户另行确认后按安装部署。

档案写入、部署与联机各有确认或状态入口。UI 后台网络、下载、扫描、启停、移除与部署 worker 先通过 `Hub::snapshot()` 取得只读 `HubContext` 并立即释放 `Hub` 锁，再在锁外执行；本地模组刷新（`refresh_mods`）亦在后台 worker 异步完成扫描与行构建，不阻塞 UI 主线程。元数据刷新先锁外 `fetch_metadata` 再短持锁 `commit_metadata`。磁盘写互斥仍由 `deployment_lock()` 文件锁与确认复核保证。档案页经 Hub 访问 v2 档案目录，Thunderstore 刷新由 core 的目录服务提供。保持这些调用点与模块约束一致。 [档案](../profiles/overview.md) · [Thunderstore](../thunderstore/overview.md)

旧 GitHub 模组安装已移除。移除预览列出指定档案条目的路径，实际删除与批量启停要求游戏关闭。启停和移除要求 v2 档案条目。 [安装](../install/overview.md) · [本地模组](../mods/overview.md)

单项和批量启停通过档案 v2 的可恢复移动事务调整启用单元，不提供单独的启停回滚。部署回滚只接受同档案下不同的安装组合，预览与执行共用候选规则，按历史清单和 Store 重建。单项和批量启停在状态已满足时返回 0，不发布内容相同的运行目录。单项操作使用 `set_mod_enabled`，成功后由调用方统一扫描刷新列表。

[第三方游戏翻译](localization.md)记录正式版加载行为、安装范围与恢复边界。

本地模组批量操作绑定活动档案、部署目标和条目快照，拒绝重复、受保护、归属不明或已变化的目标。所选启停共用一次 toggle_entries。所选移除共用 delete_mod 的依赖校验、文件变更二次确认和单次发布流程。
