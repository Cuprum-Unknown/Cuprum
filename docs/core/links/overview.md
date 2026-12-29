# 部署复制与只读硬链接

已移除旧版 `Links.json` 账本及目录链接部署。新部署经[档案 v2](../profiles/overview.md)发布。

共用工具提供两类独占目标创建能力，失败时只清理本次创建的内容：

- **独立复制（`copy_file` / `copy_tree`）**：拒绝源链接，独占创建可写副本，用于 `BepInEx/core`、`BepInEx/config`、可写资源目录、运行期数据继承及翻译暂存。面向暂存目录的复制不逐文件 `fsync`，由发布阶段原子替换清单或调用方显式同步保障持久性。
- **Store 只读硬链接（`materialize_file` / `materialize_tree`）**：用于从 Store 向运行目录发布受管模组（`plugins/`、`disabled/` 补建、CUR `patchers/`、`sprites/`）。常见可写文本配置（`.cfg`/`.ini`/`.json`/`.toml`/`.xml`/`.txt`，忽略大小写）继续独立复制；其余文件同卷优先 `fs::hard_link` 并设置只读保护以防原地写穿 Store，跨卷、达到硬链接数上限或文件系统不支持硬链接时自动回退独立复制。移除受管文件/目录时提供只读兼容清理。
