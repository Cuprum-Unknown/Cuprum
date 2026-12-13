# source_choice · overview

职责：记住用户对每个模组「生效源」的 pin，落在 `<AppData>/source-choice.json`。不联网、不碰 UI。

键：GUID 优先（去 {} 并小写）；没有 GUID 时用 DLL 词干（取字母序最小，去 .dll 后缀并小写）。键形如 guid:author.mod / dll:scavlib。

文件格式：

```json
{ "schemaVersion": 1, "choices": { "guid:a.b": "github" } }
```

失败模式：文件不存在 → 空表；JSON 坏、schemaVersion 不支持 → 报错，由调用方决定是否当作空表继续。

写盘通过 `core::atomic::replace`，在同目录创建唯一临时文件并刷盘后替换 `source-choice.json`。

兼容边界：桌面应用不再读取或改写旧来源偏好；文件格式及纯本地 API 保留。
