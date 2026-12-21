# 验证指南

按改动范围选择验证，命令与打包配方见 [justfile](../justfile)。运行 Cargo 或 NSH 前按 [AGENTS.md](../AGENTS.md) 选择本机工具链。

| 范围 | 入口 | 前置条件 |
| --- | --- | --- |
| core 单元测试 | `cargo test -p cuprum-core --lib` | 端口分配与联机测试需要绑定本机回环端口。 |
| GH-Proxy 备用线路 | `cargo test --locked -p cuprum-core --lib network::release`。联网验证另跑 `cargo test --locked -p cuprum-core --lib live_github_proxy_after_connection_refused -- --ignored` | 联网用例仅在测试客户端把 GitHub 指向拒绝连接的回环端口，通过 gh-proxy.org 下载公开的 BepInEx LTS ZIP，在临时目录校验摘要和进度后清理。 |
| 档案 v2 存储与回滚 | `cargo test --locked -p cuprum-core --lib hub::runtime_tests`、`cargo test --locked -p cuprum --lib rollback` | 自动创建一次性目录。覆盖增量移动、运行数据、冲突、中断恢复、历史精简、回滚筛选和任务卡。 |
| Bridge 宿主集成 | `cargo test -p cuprum-core --test bridge_server` | 需要允许回环 TCP，使用测试端口。 |
| 桌面 app | `just check`、`just test` | NSH 和目标平台构建环境。界面变更用 `just dev` 走相关操作。 |
| Bridge 插件 | 在 CuprumBridge 独立仓库运行 `just build` | .NET SDK、合法安装的游戏 Managed DLL；可通过 `CUPRUM_GAME_DIR` 指定。 |
| 格式与 lint | `just fmt-check`、`just clippy` | Clippy 使用默认规则，额外检查 unsafe 说明及生产代码中的 unwrap/expect。测试允许使用 unwrap/expect。 |
| 打包 | `just package-<平台>`、独立 Bridge 仓库的 `just package` | 依目标平台准备构建环境。记录构建、安装、启动与卸载的实际结果。 |

无法绑定回环端口的环境可先编译相关测试并运行其余用例，验收记录中写明跳过项。测试数量由测试输出提供。

## 需要实机的回归

- **Thunderstore 弃用包。** 在临时目录用同名不同发布者的两个 SaveManager 条目验证默认隐藏、手动显示、已安装警告与正常停用及移除。插件 GUID 相同时即使 DLL 改名也须阻止发布。
- **部署和档案。** 用临时游戏副本和独立 appdata 验证确认边界、更新、备份、冲突、部分失败和恢复。纯启停后确认没有新回滚点。安装、更新、卸载后从「部署回滚」浏览更早的部署，检查变更预览、档案改名、清理后回滚及新增数据保留。验证本地导入与旧 `github:` 身份的离线读取。Thunderstore 多包覆盖中断后复用已验证的缓存。 [部署与提交](core/profiles/overview.md#部署与提交)
- **联机。** Windows 和 Linux/Proton 上用对应游戏及 Bridge 构建执行 R1–R11，记录实际端口来源、游戏回报、直连或中继、退出与重进路径。 [双机工单](bridge/w4-tickets/README.md)
- **安装包。** 安装、启动、升级与卸载验证各自记录。跨平台打包成功只证明产物生成，运行结果在目标系统确认。 [发行要求](features/packaging.md)

保留提交、平台、版本、测试操作、预期与实际。日志和快照须脱敏。旧覆盖矩阵与历史基线见[归档](archive/TEST-PLAN.md)。
