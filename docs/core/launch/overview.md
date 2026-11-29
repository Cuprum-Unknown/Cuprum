# 启动游戏

`Hub::launch_game` 从已选游戏根解析 Steam AppID，优先交给 `steam://rungameid/<id>`。打开 URL 失败时走平台回退入口，调用成功表示已将启动交给 Steam。

游戏实际运行状态由进程检测和 Bridge 提供。Linux/Proton 的启动继续走 Steam，以保留游戏在用户环境中的兼容工具和 BepInEx 配置。 [实现](../../../crates/core/src/launch.rs) · [Steam 库与 AppID](../steam/overview.md)
