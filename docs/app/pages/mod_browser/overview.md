# 模组浏览

[页面入口](../../../../crates/app/src/pages/mod_browser.rs)负责平台切换、分页和滚动位置。Thunderstore 与 Nexus 共享搜索词，各自保存排序、安装状态筛选和详情选择。CUR 有[独立页面](../remote/overview.md)。

| 位置 | 职责 |
| --- | --- |
| [toolbar.rs](../../../../crates/app/src/pages/mod_browser/toolbar.rs) | 搜索输入、平台切换和筛选控件 |
| [layout.rs](../../../../crates/app/src/pages/mod_browser/layout.rs) | 宽窄布局、详情与键盘焦点 |
| [cover.rs](../../../../crates/app/src/pages/mod_browser/cover.rs) | 封面图片和占位显示 |
| [feedback.rs](../../../../crates/app/src/pages/mod_browser/feedback.rs) | 无结果提示、错误详情与重试 |
| [nexus.rs](../../../../crates/app/src/pages/mod_browser/nexus.rs) | Nexus 筛选、排序、卡片和详情，专属子模块放在 `nexus/` |
| [thunderstore.rs](../../../../crates/app/src/pages/mod_browser/thunderstore.rs) | Thunderstore 视图、筛选、排序和详情，专属子模块放在 `thunderstore/` |
