# 启动游戏

`Hub::launch_game` 从已选游戏根解析 Steam AppID，优先交给 `steam://rungameid/<id>`。打开 URL 失败时走平台回退入口，调用成功表示已将启动交给 Steam。

游戏实际运行状态由进程检测和 Bridge 提供。Linux/Proton 的启动继续走 Steam，以保留游戏在用户环境中的兼容工具和 BepInEx 配置。 [实现](../../../crates/core/src/launch.rs) · [Steam 库与 AppID](../steam/overview.md)

档案 v2 部署后，应用验证 Doorstop 选用的运行目录，再交给 Steam。Steam 库使用同一份安装内的配置。

## Linux/Proton 独立运行目录验收

用 Steam 的临时启动选项运行原型。将下面两个路径换成本机的仓库脚本和已发布的运行副本目录。最后一个路径参数指向包含 `game` 与 `generation.json` 的目录。

```text
PROTON_LOG=1 bash "/path/to/Cuprum/scripts/probe-proton-runtime.sh" "/path/to/runtime-…" %command%
```

脚本识别 Proton 的 `waitforexitandrun`，仅替换 Casualties Unknown 的 EXE 参数，保留 Steam 注入的环境和原有启动参数，并从副本的游戏目录运行。Steam 生成的命令形态有变化时应停止测试并查看启动错误。保持现有 BepInEx 启动配置，例如已有的 `WINEDLLOVERRIDES`。核验实际 EXE 路径、图形、Bridge 和联机后恢复原启动选项。 [Valve Proton 调试文档](https://github.com/ValveSoftware/Proton/blob/proton_11.0/docs/DEBUGGING-LINUX.md#starting-a-different-binary)

## 档案 v2 的 Doorstop 启动

`build` 发布档案自己的 `BepInEx` 目录。游戏关闭时，`select` 原子更新 Steam 安装中的 Doorstop 4 配置，首次切换保留原配置字节。Steam 库、桌面应用和 v2 命令行均按原 App ID 启动游戏，Doorstop 读取同一份配置，加载选中档案的预加载器。切换与回滚只有这一个活动指针。Linux/Proton 沿用游戏原有的注入设置。若曾设置过显式 Doorstop 目标的 Steam 启动参数，需要清除该覆盖项。 [Unity Doorstop 配置](https://github.com/NeighTools/UnityDoorstop#doorstop-configuration)
