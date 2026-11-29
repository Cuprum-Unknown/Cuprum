# 启动游戏

`Hub::launch_game` 从已选游戏根解析 Steam AppID，优先交给 `steam://rungameid/<id>`。打开 URL 失败时走平台回退入口，调用成功表示已将启动交给 Steam。

游戏实际运行状态由进程检测和 Bridge 提供。Linux/Proton 的启动继续走 Steam，以保留游戏在用户环境中的兼容工具和 BepInEx 配置。 [实现](../../../crates/core/src/launch.rs) · [Steam 库与 AppID](../steam/overview.md)

使用独立部署快照的验证安装时，Hub 在启动前检查固定 Plugins 入口。首次迁移中断且旧目录仍待恢复时，停止应用内启动并报告保留位置。 [部署快照](../profiles/generations.md)
