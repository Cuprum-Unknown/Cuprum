# 模组浏览

[页面入口](../../../../crates/app/src/pages/mod_browser.rs)负责平台切换、分页和滚动位置。Thunderstore 与 Nexus 共享搜索词，各自保存排序、安装状态筛选和详情选择。CUR 有[独立页面](../remote/overview.md)。

| 位置 | 职责 |
| --- | --- |
| [search.rs](../../../../crates/app/src/pages/mod_browser/search.rs) | 在已加载的两个目录中查找匹配条目 |
| [toolbar.rs](../../../../crates/app/src/pages/mod_browser/toolbar.rs) | 搜索输入、平台切换和筛选控件 |
| [layout.rs](../../../../crates/app/src/pages/mod_browser/layout.rs) | 宽窄布局、详情与键盘焦点 |
| [cover.rs](../../../../crates/app/src/pages/mod_browser/cover.rs) | 封面图片和占位显示 |
| [feedback.rs](../../../../crates/app/src/pages/mod_browser/feedback.rs) | 无结果提示、错误详情与重试 |
| [nexus.rs](../../../../crates/app/src/pages/mod_browser/nexus.rs) | Nexus 筛选、排序、卡片和详情，专属子模块放在 `nexus/` |
| [thunderstore.rs](../../../../crates/app/src/pages/mod_browser/thunderstore.rs) | Thunderstore 视图、筛选、排序和详情，专属子模块放在 `thunderstore/` |

## 搜索与刷新

Thunderstore 以完整的 `namespace-name` 标识包。同名不触发替换或迁移，部署检查插件 BepInEx GUID 冲突。浏览默认隐藏 `is_deprecated = true` 的包，可勾选显示。已安装页对弃用包独立显示警告，禁用和移除仍可用。弃用状态不影响依赖解析。 显示弃用包的选项仅在本次浏览生效。

NSH 的 `async_computed` 跟踪规范化后的搜索词与目录文本快照。连续输入时，最后一次变化后等待 100 毫秒，再由后台任务匹配两平台。搜索词仅在内存中使用。已有结果在新结果就绪前继续显示，清空输入立即恢复原有筛选下的列表。

匹配结果按平台分别保存条目标识。展示时按当前目录、可见性和安装状态筛选，再按当前排序分页。目录刷新或查询变化后，过期任务无法覆盖新结果。搜索失败时可重试，重试只重新匹配本地目录。
