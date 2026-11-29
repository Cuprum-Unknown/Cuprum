# 内容库

默认根为 `<appdata>/Store`，可由设置指定。每个 `mods/<modId>/<version>/` 包含 `payload/` 和 `entry.json`，清单记录来源及逐文件相对路径、长度和 SHA-256。ID 和版本必须是合法单段路径。

导入使用暂存载荷并拒绝链接与非普通文件。上限为 4096 个文件、单文件 512 MiB。同版本内容由调用方在复用前核对，冲突不得覆盖。部署前通过 Store 清单验证载荷，部署归属由 Links 负责。删除 Store 版本前由调用方检查部署与档案引用。 [实现](../../../crates/core/src/store.rs) · [部署](../profiles/overview.md)
