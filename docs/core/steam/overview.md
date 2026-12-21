# Steam 库与 AppID

`steam` 通过平台候选根目录读取 Steam 库，并在库的 `steamapps/common` 下查找游戏。库清单和 App manifest 的读取集中在 `steam/library.rs` 和 `steam/vdf.rs`。

自动检测先枚举各库 common 下名称包含 Casualties 的目录。只有一个普通候选时直接返回；多个候选或链接仍优先匹配游戏清单，再按目录回退。

路径探测与 AppID 解析只读本地文件。UI 通过 Hub 设置游戏路径和触发启动，平台命令的调用由 `launch` 管理。 [实现](../../../crates/core/src/steam.rs) · [启动](../launch/overview.md)
