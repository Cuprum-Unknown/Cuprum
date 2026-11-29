# Hub

`Hub` 持有设置、缓存目录、部署状态和游戏联动服务。启动时加载本地状态、开启日志并创建服务。后台任务和界面快照由 app 管理。 [应用入口](../../app/overview.md)

| 改动 | 源码入口 |
| --- | --- |
| 游戏目录、设置、路径和启动 | [Hub](../../../crates/core/src/hub.rs) |
| 本地模组、托管归属、启停与删除 | [本地模组](../../../crates/core/src/hub/local_mods.rs) |
| 包计划、依赖检查和确认部署 | [包计划](../../../crates/core/src/hub/package_plan.rs) · [部署约束](../profiles/overview.md#部署与提交) |
| 档案应用和迁移 | [档案应用](../../../crates/core/src/hub/profile_deployment.rs) · [迁移](../../../crates/core/src/hub/migration.rs) |
| BepInEx 安装和修复 | [BepInEx](../../../crates/core/src/hub/bepinex.rs) |
| 目录刷新与来源偏好 | [目录](../../../crates/core/src/hub/catalogues.rs) |
| GitHub Releases 和 Nexus 接入 | [GitHub](../../../crates/core/src/hub/github.rs) · [Nexus](../../../crates/core/src/hub/nexus.rs) |
| Thunderstore 精确版本、依赖与续装 | [Thunderstore](../../../crates/core/src/hub/thunderstore.rs) |
| 房间与游戏桥状态 | [联机](../../../crates/core/src/hub/multiplayer.rs) · [桥宿主](../../../crates/core/src/hub/bridge_host.rs) |

## 调用边界

档案写入、部署与联机各有确认或状态入口。UI 通过后台任务执行网络与部署，现有档案页也会调用 `ProfileStore`，Thunderstore 刷新由 core 的目录服务提供。保持这些调用点与模块约束一致。 [档案](../profiles/overview.md) · [Thunderstore](../thunderstore/overview.md)

准备普通 GitHub 安装时会先检查游戏进程并确保 Plugins 目录存在。依赖预检通过后才下载，暂存载荷复查通过后才交给确认。删除预览只统计范围，实际删除与批量启停要求游戏关闭。散装模组的单项启停走安全改名条件。 [安装](../install/overview.md) · [本地模组](../mods/overview.md)
