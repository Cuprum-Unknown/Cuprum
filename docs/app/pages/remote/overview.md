# CUR 页面

[CUR 页面](../../../../crates/app/src/pages/remote.rs)展示 CUR 社区包。目录支持按来源（官方 CUR 与已启用的第三方 CUR v3 源）、包类型（`mod`/`patch`/`fork`/`assets`/`localization`/`metapack`）与搜索词（名称、ID、简介、标签）筛选，官方目录每页最多 50 个。展开包行才读取该包的版本索引，显示可用版本、来源、许可证和可展开描述；单包失败仅影响本行，可原位重试。安装预览仍由任务中心展示。顶栏提供「加载本地配方…」，可选取本地 `.toml` 或 `.json` CUR v3 配方并在任务中心审阅变更、外部域名告警、目录落点及手动源文件选择，全部必填手动文件就绪后才可应用。第三方 CUR 源在「设置 → 服务」中添加、启停或移除。

进入页面时，如果还没有目录，社区包区触发一次后台读取。读取由应用级 worker 持有，离开页面后请求仍可完成。已有目录在刷新期间可浏览；刷新失败时显示原因并保留内存中的目录，若没有可用目录则尝试已验证的本地缓存。只有与当前目录相符的版本索引和异步预览结果会显示。刷新结果与当前目录完全一致时复用已加载版本，并允许失败的包重试。Bridge 快捷入口读取目录后只查询 Bridge 的版本，再用同一快照预览；不替换 CUR 页的目录。

「帮助」在社区包区内展开，提供使用须知和投稿流程摘要。外部链接只在点击后经既有 HTTPS 浏览器入口打开，目标为 Cuprum-Store 的固定文档。简体中文界面打开中文版使用须知。

- [使用须知](https://github.com/Cuprum-Unknown/Cuprum-Store/blob/main/cur/POLICIES.md)
- [使用须知（简体中文）](https://github.com/Cuprum-Unknown/Cuprum-Store/blob/main/cur/POLICIES.zh-CN.md)
- [贡献指南](https://github.com/Cuprum-Unknown/Cuprum-Store/blob/main/cur/README.md)

索引格式、预览和已确认部署由 core 负责。 [CUR 社区包](../../../core/cur/overview.md)
