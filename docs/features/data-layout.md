# 应用数据布局

以下列出已实现的默认路径。应用数据根通常是 Windows 的 `%LOCALAPPDATA%\Cuprum`、Linux 的 `$XDG_DATA_HOME/Cuprum`（默认 `~/.local/share/Cuprum`）或 macOS 的 `~/Library/Application Support/Cuprum`。Store 和备份根可通过设置指定。 [平台目录](../core/platform/overview.md) · [内容库](../core/store/overview.md)

```
<appdata>/
  Settings.json
  Theme.toml                     # 可选的本地主题
  Store/mods/<modId>/<version>/  # payload/ 与 entry.json
  Profiles-v2.json
  profiles-v2.lock               # 档案目录写入锁
  deployment.lock                # 全局部署事务锁
  Localizations.json             # 按安装 ID 和目标名记录受管第三方译本
  Localization-pending.json      # 单个译本未完成事务
  Toggle-v2.json                 # 仅启停事务期间存在
  Runtimes/<安装 ID>/<运行 ID>/  # deployment.json、generation.json、game/BepInEx
    disabled/                    # 已停用单元
    mod-data/                    # 暂无匹配单元的数据
    unselected                   # 新运行目录待选用标记
    compacted                    # 已开始精简，须从 Store 重建
  DevMods/<档案 ID>/             # 按档案独立的开发者模组可写目录（不入 Store）
  multiplayer.json
  Tools/easytier/<version>/
  UniversalMetadataCache.json    # 社区目录 6h
  UniversalMetadataHttpState.json  # ETag / Last-Modified
  GithubSourcesCache.json        # 旧来源缓存，仅离线读取
  Sources/manifest.json          # 旧来源清单，仅离线读取
  Cache/Thunderstore/packages.json
  Cache/CurCatalog-v3.json           # 官方 CUR v3 目录缓存
  Cache/CurCatalog-v3-<id>.json      # 第三方只读 CUR v3 目录缓存
  Cache/GistRestore/<stem>.cupkg     # Gist 恢复临时档案清单
  Cache/Downloads/<stamp>-<pid>/<asset 文件名>
  cache/game-icon.png                # 从本机游戏提取的缓存图标（含 .stamp）
  CurDescriptionImages/              # CUR Markdown 描述图片缓存（最多 64 文件）
  Backups/<备份目录>/
  Staging/<nanos>-<pid>/
  IconCache/<sha256 前 32>.img
  Logs/Log yyyy-MM-dd_HH-mm-ss.log
  Crash Reports/...
  GithubOAuth.dat / GithubOAuth.key  # GitHub OAuth 令牌（CUK9 + AES-256-GCM）
  GithubGistState.json               # GitHub 登录名与绑定 Secret Gist ID
```

插件目录只由用户指定，Hub 不复制游戏文件到仓库；所有路径判断都基于“真实大小写解析后的绝对路径 + is_inside”。

部署仅使用 [v2 运行目录](../core/profiles/generations.md)。旧 Profiles 目录、链接账本和旧部署事务记录不再读取，升级不删除这些文件。
