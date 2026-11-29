# GitHub Releases

`github` 解析 release、资产与限流响应。Hub 调用 `releases/latest`，缺失时查一条 release 列表，发布版本按需查询。持久缓存的是来源清单，release 结果留在调用方的界面状态。

资产按清单文件名精确选择，必要时仅回退到唯一同形的可安装资产。手动版本检查不会下载资产。认证只使用本机保存的 GitHub token，网络传输走 `network`。 [解析与错误类型](../../../crates/core/src/github.rs) · [来源清单](../sources/overview.md)
