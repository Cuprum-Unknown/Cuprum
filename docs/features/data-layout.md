# 应用数据布局

以下列出已实现的默认路径。应用数据根通常是 Windows 的 `%LOCALAPPDATA%\Cuprum`、Linux 的 `$XDG_DATA_HOME/Cuprum`（默认 `~/.local/share/Cuprum`）或 macOS 的 `~/Library/Application Support/Cuprum`。Store 和备份根可通过设置指定。 [平台目录](../core/platform/overview.md) · [内容库](../core/store/overview.md)

```
<appdata>/
  Settings.json
  Theme.toml                     # 可选的本地主题
  Store/mods/<modId>/<version>/  # payload/ 与 entry.json
  Profiles-v2.json
  Localizations.json             # 按安装 ID 和目标名记录受管第三方译本
  Localization-pending.json      # 单个译本未完成事务
  Toggle-v2.json                 # 仅启停事务期间存在
  Runtimes/<安装 ID>/<运行 ID>/  # deployment.json、generation.json、game/BepInEx
    disabled/                    # 已停用单元
    mod-data/                    # 暂无匹配单元的数据
    unselected                   # 新运行目录待选用标记
    compacted                    # 已开始精简，须从 Store 重建
  Profiles/<name>.json
  Profiles/active.txt
  Links.json
  Thunderstore-install.json      # 多包安装的续装记录
  multiplayer.json
  Tools/easytier/<version>/
  UniversalMetadataCache.json    # 社区目录 6h
  UniversalMetadataHttpState.json  # ETag / Last-Modified
  HubConfigCache.{stable|prerelease}.json
  HubConfigHttpState.{stable|prerelease}.json
  GithubSourcesCache.json        # 旧来源缓存，仅离线读取
  Sources/manifest.json          # 旧来源清单，仅离线读取
  source-choice.json            # 旧来源偏好；不再读取或写入
  Cache/Thunderstore/packages.json
  ImportedModlist.json
  Backups/<备份目录>/
  Cache/Downloads/<stamp>-<pid>/<asset 文件名>
  Staging/<nanos>-<pid>/
  IconCache/<sha256 前 32>.img
  Logs/Log yyyy-MM-dd_HH-mm-ss.log
  Crash Reports/...
  NexusApiKey.dat / NexusApiKey.key
  GithubToken.dat / GithubToken.key
```

插件目录只由用户指定，Hub 不复制游戏文件到仓库；所有路径判断都基于“真实大小写解析后的绝对路径 + is_inside”。

独立部署验证接口在游戏安装的 `BepInEx/.cuprum-deployments` 下保存快照、首次迁移记录和原 Plugins。验证档案的 JSON 会记稳定 ID。此布局用于隔离部署的验证阶段。 [部署快照](../core/profiles/generations.md)
