# GitHub Releases

`github` 提供 Release、资产与限流响应的解析。GitHub token 的设置接口仅用于凭据保存、清除与 API 限流验证。

独立模组清单及其 Release 查询、资产挑选、GH-Proxy 回退和下载已移除。CUR 使用已验证索引中的精确 Release URL 与 SHA-256，不按仓库猜测版本或资产；BepInEx 和 EasyTier 的固定发行版下载保留。 [CUR](../cur/overview.md) · [BepInEx](../install/overview.md#bepinex-本体) · [解析](../../../crates/core/src/github.rs)
