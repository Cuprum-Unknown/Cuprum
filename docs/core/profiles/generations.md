# 档案 v2 的部署快照

每份运行目录的 `generation.json` 描述运行副本，`deployment.json` 记录档案内容和部署单元。构建时验证 Store 来源、文件摘要、布局、目标名和插件 GUID。Doorstop 选择实际运行副本。切换与中断恢复见[档案 v2](overview.md)。

Plugins 中新增的普通数据可随运行副本继承，路径冲突、链接或特殊文件会阻止发布。已有 v2 档案中标为 `legacy:preserved-directory` 的资源目录禁止 DLL 和链接，重建时复制并核对前后目录清单。旧独立世代和链接迁移已经移除。

## 独立运行目录验证

使用 `cargo run --locked -p cuprum-core --example runtime_image -- <游戏目录> <应用数据目录> <档案名> <Store 目录> <已存在的输出目录>` 从 Profiles-v2.json 按名称读取档案并构建可丢弃的运行目录。输出包含独立游戏文件、BepInEx 核心、校验后的 Plugins 和部署清单。基础游戏的 Plugins、配置、patchers 和历史世代不参与复制。验证工具使用普通副本，拒绝输出到原游戏和 Store 内。构建失败只清理本次暂存，现有启动入口保持原样。验证工具为每份副本生成独立的 BepInEx 配置，设置 `HideManagerGameObject = true`，使 Bridge 在加载场景后可以处理握手。patchers 初始为空。用同一安装的输出目录构建下一代时，可以在命令末尾加上 `--from-runtime <上一代目录名>`。先关闭游戏，再从上一代复制 `BepInEx/config`。来源必须是已发布的运行目录，且清单中的档案 ID 必须一致，允许档案改名和模组版本变化。配置树内的链接会让构建中止，旧副本仍可使用。插件内的新增数据遵循 v2 的继承规则。游戏存档不在此流程内。
