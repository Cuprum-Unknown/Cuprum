# GitHub Releases

`github` 提供 限流响应的解析。GitHub token 的设置接口仅用于凭据保存、清除与 API 限流验证。

独立模组清单及其 Release 查询、资产挑选和下载已移除。CUR 使用已验证索引中的精确 Release URL 与 SHA-256，不按仓库猜测版本或资产；BepInEx 和 EasyTier 的固定发行版下载保留。 [CUR](../cur/overview.md) · [BepInEx](../install/overview.md#bepinex-本体) · [解析](../../../crates/core/src/github.rs)

## GH-Proxy 备用线路

启用后，CUR 安装、整合包补齐 CUR、BepInEx LTS 和 EasyTier 可在连接失败时通过 `gh-proxy.org` 匿名重试一次。只发送原始公开 Release 资产地址（允许 `.zip`/`.7z`/`.rar`/`.dll`/`.json`/`.cfg`/`.toml`/`.png`/`.ogg`/`.wav`），各入口在解包或组装前按索引或程序固定的 SHA-256 验证。BepInEx 实验版、GitHub API、索引、图片和其他下载源均不走该线路。详见[网络约束](../network/overview.md)。
