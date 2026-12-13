# 旧 GitHub 来源格式与离线兼容

职责：把外部维护的清单（仓库列表）解析成可校验条目，判断它匹配哪个已安装模组，并保存清单缓存。解析与缓存不联网；HTTP 拉取只在 `Hub`（经 `core::network`）。

`sources/repo.rs` 校验仓库标识，`sources/manifest.rs` 校验清单并处理本地清单读取，`sources/matching.rs` 匹配单条模组身份，`sources/resolution.rs` 负责在候选条目和来源之间选优。

输入：清单 JSON 文本。输出：`SourceManifest`（entries + skipped）。

匹配顺序：guid > dll 文件名 > 条目 name。name 命中只作兜底（用户已拍板），上层应把它当低置信证据展示，不能当定案。

失败模式：整份清单不是 JSON、或 schemaVersion 不支持 → 拒绝；单条条目字段非法 → 丢弃并记下下标与名称，不影响其它条目。

边界：
- 仓库标识只接受 owner/name，字符集 A-Za-z0-9._-，拒绝 ".."、".git" 结尾、首尾点划。这些值会拼进 api.github.com 路径，所以宁可直接拒绝。
- dll 字段存文件名；比较时先按大小写不敏感去掉尾部 .disabled、再去掉 .dll，然后按 alphanumeric+小写归一化。这套规范化只用于 dll，不影响 guid/name。
- 未知字段拒绝（deny_unknown_fields），避免字段拼错后静默失效。

清单 v1（2026-11-15 已拍板）：

```json
{
  "schemaVersion": 1,
  "generatedAt": "2026-11-15T00:00:00Z",
  "mods": [
    {
      "name": "ScavLib",
      "repo": "starfi5h/ScavLib",
      "match": { "guid": "Starfi5h.ScavLib", "dll": ["ScavLib.dll"], "name": ["ScavLib"] },
      "depends": [
        { "name": "CoreLib", "minimumVersion": "1.2.0" },
        { "guid": "Starfi5h.ScavLib", "optional": true }
      ],
      "asset": "ScavLib-1.2.3.zip",
      "notes": "optional"
    }
  ]
}
```

旧清单字段保留用于读取历史文件，不驱动在线检查、安装、更新或依赖获取。

Hub 只读取 `<AppData>/GithubSourcesCache.json`，没有有效缓存时回退到 `<AppData>/Sources/manifest.json`；不会刷新、改写或删除这两个文件。匹配仅用于已有档案来源身份的离线识别，不将旧条目发布到 CUR 或其他目录。`Repo` 与 GUID 归一化仍供其他模块使用。
