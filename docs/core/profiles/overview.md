# 模组档案与部署

## 档案 v2 与独立运行目录

`Profiles-v2.json` 记录 `schemaVersion: 2`、按稳定 ID 索引的 `profiles` 和 `installations`。档案记录名称及模组版本、启停、来源和依赖。改名修改名称字段。每条安装记录绑定游戏目录。活动档案从该安装的 `doorstop_config.ini` 目标与对应运行目录清单读取。没有全局激活标记。安装的运行副本发布至应用数据下的 `Runtimes/<installationId>/<runtimeId>`。新目录使用 `i-<16 位十六进制>` 和 `r-<16 位十六进制>`。已发布目录保留原 ID。

发布和选用是两个操作。选用前检查副本存在并属于该档案，随后原子写入 Doorstop 配置。首次切换在游戏目录保留 `doorstop_config.ini.cuprum-original`。桌面回滚使用历史模组快照和当前配置重新构建，其他安装的选择独立保存。v2 写入原子替换整份文件，写入之间由文件锁串行化。读取拒绝其他版本及无法识别的字段。桌面应用使用 v2 构建、切档和更新。活动档案的模组清单以所选运行目录的快照为准。

设置向导和模组档案页提供 Windows/Linux 首次迁移。确认前读取旧档案、现有 Plugins 和加载器配置。迁移从库重建现有条目，保留散装文件和目录，在新运行副本中复制 config 与 patchers，最后复核目录内容再切换 Doorstop。旧档案文件、原 Plugins 和原加载器配置继续留在原处。存在待恢复事务、目录内容改变或无法无损复制的链接时停止。纯净安装可用同一入口创建并启用空的 Default 档案。CUR 条目携带可选的 `cur` 关系字段，旧档案可省略；切换和启停继续验证已安装包的依赖和冲突。

手工验证使用 `cargo run --locked -p cuprum-core --example profile_catalog -- <app-data> <命令> …`。使用 `create <名称>` 和 `register <游戏目录>` 取得档案 ID 与安装 ID。用 `entries <档案 ID> <模组清单 JSON>` 设置模组条目，再用 `build <安装 ID> <档案 ID> <Store> [配置来源运行目录 ID]` 构建。用 `select <安装 ID> <档案 ID> <运行目录 ID>` 保存选择，`selected <安装 ID>` 查看原游戏 EXE 与档案预加载器路径，`list` 查看状态。构建或选用均不会启动游戏。`launch <安装 ID>` 经 Steam 常规入口启动。
