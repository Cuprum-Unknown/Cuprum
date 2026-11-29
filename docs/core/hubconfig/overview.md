# 公告与发布信息

`HubConfigService` 按应用版本选 stable 或 prerelease 频道。频道各自维护内容缓存和 HTTP 状态，正常刷新窗口为 30 分钟。请求使用条件头，远端响应须通过体积和格式校验，链接只保留 HTTPS。

Hub 的 `hub_config_cached` 是只读入口。网络或解析失败时，服务保留最后有效缓存，空缓存由调用方决定展示。 [实现](../../../crates/core/src/hubconfig.rs)
