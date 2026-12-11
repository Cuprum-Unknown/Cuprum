# CUR 页面

[CUR 页面](../../../../crates/app/src/pages/remote.rs)展示 CUR 社区包和旧 GitHub 清单。社区包区使用既有搜索词筛选索引中的可用版本，安装预览仍由任务中心展示。

进入页面时，如果还没有索引，社区包区触发一次后台读取。读取由应用级 worker 持有，离开页面后请求仍可完成。成功结果在本次运行期间复用，「刷新社区包」可重新读取。进行中的请求禁用刷新按钮，失败时在社区包区显示原因并保留上一次成功读取的内容。

「帮助」在社区包区内展开，提供使用须知和投稿流程摘要。外部链接只在点击后经既有 HTTPS 浏览器入口打开，目标为 Cuprum-Store 的固定文档。简体中文界面打开中文版使用须知。

- [使用须知](https://github.com/Cuprum-Unknown/Cuprum-Store/blob/main/cur/POLICIES.md)
- [使用须知（简体中文）](https://github.com/Cuprum-Unknown/Cuprum-Store/blob/main/cur/POLICIES.zh-CN.md)
- [贡献指南](https://github.com/Cuprum-Unknown/Cuprum-Store/blob/main/cur/README.md)

索引格式、预览和已确认部署由 core 负责。 [CUR 社区包](../../../core/cur/overview.md)
