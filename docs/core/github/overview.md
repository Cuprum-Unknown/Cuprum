# GitHub Releases

`github` 解析 release、资产与限流响应。Hub 调用 `releases/latest`，缺失时查一条 release 列表，发布版本按需查询。持久缓存的是来源清单，release 结果留在调用方的界面状态。切换 GH-Proxy 后，下次查询或下载立即读取新设置。界面清除失败和等待中的查询状态，忽略旧设置下尚未返回的结果。

资产按清单文件名精确选择，必要时仅回退到唯一同形的可安装资产。手动版本检查不会下载资产。认证只使用本机保存的 GitHub token，网络传输走 `network`。 [解析与错误类型](../../../crates/core/src/github.rs) · [来源清单](../sources/overview.md)

启用 `githubProxyFallback` 后，公开 Release 的版本检查和资产下载分别在直连遇到连接故障或超时时尝试一次匿名代理。查询回退只使用已在远程公开来源清单中列出的仓库。认证错误、限流、TLS 校验错误、响应格式错误和本地文件错误走原有失败处理。代理版本结果用于展示。安装选包以 GitHub 官方 API 的响应为准。

代理下载要求官方响应给出所选仓库、tag 和文件名对应的 SHA-256。保存了 token 时，还要通过匿名 GitHub API 确认同一资产公开可读。先校验官方资产 URL，再拼接固定代理前缀。下载后核对摘要，匹配才继续解包。失败清理本次下载目录，缺少摘要或无法确认公开性时提示手动导入。 [GH-Proxy 调用规则](https://gh-proxy.com/docs/github-accelerator)
