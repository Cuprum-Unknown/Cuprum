# UCU Mod Manager：Nexus OAuth 调研

调研日期：2026-12-05。状态：仅调研，不代表 Cuprum 已实现 OAuth；待核心功能稳定后再评审接入。未申请应用注册、未发起真实授权请求。

## 结论

UCU Mod Manager 0.2.0 使用 OAuth 2.0 Authorization Code + PKCE（S256）、系统浏览器及本地回环 HTTP 回调。应用已配置自己的公开 Client ID，无需内置 client secret 或远端回调服务器。Cuprum 可借鉴其模块边界，但必须使用 Nexus 为 Cuprum 分配的应用身份，不能复用 UCU 的身份或凭据。

## 源码依据

调研基于 [ArchBlake/UCUModManager 的固定提交 7187215](https://github.com/ArchBlake/UCUModManager/tree/7187215bed8c1df8db9d2581e1e2dd88f55b9887) 和 [0.2.0 发布日志](https://www.nexusmods.com/scavprototype/mods/405?tab=logs)。

| 文件（项目源码目录下） | 职责与观察 |
| --- | --- |
| `App/NexusOAuthAppConfiguration.cs` | 公开应用身份、固定 IPv4 回环回调；无 client secret。 |
| `Core/Nexus/NexusOAuthPkce.cs` | 32 字节安全随机 verifier 与独立 state；SHA-256 后 Base64URL 无填充。 |
| `Core/Nexus/NexusOAuthClient.cs` | 构造授权 URL、提交 authorization_code / refresh_token 表单、解析有效期和刷新令牌。 |
| `Core/Nexus/NexusOAuthAuthorizationCoordinator.cs` | 先启动监听器再打开系统浏览器；接收并验证回调后交换令牌。 |
| `Core/Nexus/NexusOAuthLoopbackCallbackListener.cs` | 仅回环 HTTP、固定端口、三分钟超时及取消；返回静态浏览器响应。 |
| `Core/Nexus/NexusOAuthCallbackValidator.cs` | 校验协议、主机、端口、路径与 state；拒绝重复关键参数。 |
| `Core/Nexus/NexusOAuthTokenValidator.cs` | 通过 OpenID 配置获取签名密钥，验证 JWT 并提取账号和会员信息。 |
| `Core/Nexus/NexusOAuthTokenProvider.cs` | 缓存有效令牌，过期时刷新，使用信号量串行化，失效时要求重新登录。 |
| `App/NexusOAuthTokenStore.cs` | Windows DPAPI 当前用户加密、临时文件原子替换、断开时清除本地凭据。 |
| `Core/Nexus/NexusModsApiClient.cs` | 使用 Bearer Token 调用 API。 |

这里的 App / Core 分别指上游 `src/UcuModManager.App` 与 `src/UcuModManager.Core`。只记录机制，不复制上游实现。

## 流程与安全边界

1. 生成一次性 verifier 和 state，计算 S256 challenge。
2. 绑定已注册的本地回环地址，再打开 Nexus 授权页面。
3. 用户在 Nexus 官方页面登录并同意授权，浏览器返回一次性 code。
4. 严格验证回调目标、state、参数数量及授权错误，使用原 verifier 交换令牌。
5. 验证令牌和账号状态，将令牌安全保存；到期刷新，撤销或失效时重新授权。

官方示例使用 `https://users.nexusmods.com/oauth/authorize` 和 `https://users.nexusmods.com/oauth/token`。Cuprum 的 Client ID、redirect URI、scope 及实际令牌验证规则应以自己的注册结果及当时的官方协议为准。

注意事项：

- UCU 的 JWT 验证关闭 audience 校验，并保留历史签名公钥；这两点不能未经官方确认直接沿用。
- UCU 的 DPAPI 不能直接用于 Linux；Cuprum 需比较 Windows DPAPI、Linux Secret Service、macOS Keychain 与已有本地凭据存储。现有 AES-GCM 密钥与密文同目录，不等价于系统密钥库。
- 回调响应不得包含 code、state 或 token；令牌不能进入日志、诊断、错误回显或第三方代理。授权端点应固定为经核实的 HTTPS 地址，不能将凭据转发至未授权主机。
- 取消、占用端口、错误 state、重复参数、超时、刷新竞争、撤销、跨用户凭据读取都应覆盖测试。区分临时网络错误与明确撤销，不能因普通断网清除有效凭据。
- OAuth 仅改善认证，不改变 Nexus 下载权限。免费用户继续通过官方允许的交互式下载入口，禁止绕过 Premium、下载页或限流。

## Cuprum 现状与候选方案

个人 Nexus API v1 客户端已移除（现仅保留只读社区目录、浏览器 `?tab=files` 跳转与本地压缩包导入）；本地 AES-256-GCM 凭据封装已抽象为 `core::secret_store`。详见 [凭据存储](../core/secret_store/overview.md) 与 [服务与凭据](../features/services.md)。

建议独立 OAuth 编排、回调监听、令牌提供与存储接口；Nexus API 客户端仅消费经验证的认证上下文。沿用后台任务和系统浏览器入口，不牵涉包身份、求解器或部署事务。优先评估成熟 Rust OAuth/JWT/系统密钥库 crate，确认许可证、维护状态、依赖体积和各平台行为后再选型，不自行实现认证协议。现有 API Key 测试路径保留到迁移验收，公开分发须遵守 Nexus 注册要求。

## 排期及验收

- 当前优先稳定 Store / Profile、安装更新、联合依赖求解与部署恢复；不因此提前发布正式版。
- 有稳定测试构建后，准备应用名称、说明、Logo、源码链接、回调地址及 API 用途说明，联系 Nexus 支持申请 Cuprum 自己的应用身份。
- 注册时机不能简单等同于稳定版发布时间：Nexus 官方要求面向广大用户的应用按规定注册，即使标为预发布也应核对适用要求。个人 API Key 仅用于政策允许的测试或个人用途。
- 获得正式应用配置、完成安全设计与库选型评审后再编码；先做模拟回调、令牌刷新、存储失败和无网络测试，再进行授权的实际登录、账号识别及 Premium / 免费用户验收。
- 通过 Linux / Windows 实机验收，再决定是否纳入正式发布；macOS 单列验证。尚未测量依赖体积或验证真实 OAuth 服务。

## 参考资料

- [Nexus Mods 官方 OAuth2 / PKCE 示例](https://github.com/Nexus-Mods/oauth2-demo-app)
- [Nexus Mods API Acceptable Use Policy](https://help.nexusmods.com/article/114-api-acceptable-use-policy)（官方应用注册联系邮箱：support@nexusmods.com）
- [上游 OAuthClient](https://github.com/ArchBlake/UCUModManager/blob/7187215bed8c1df8db9d2581e1e2dd88f55b9887/src/UcuModManager.Core/Nexus/NexusOAuthClient.cs)
- [上游授权编排](https://github.com/ArchBlake/UCUModManager/blob/7187215bed8c1df8db9d2581e1e2dd88f55b9887/src/UcuModManager.Core/Nexus/NexusOAuthAuthorizationCoordinator.cs)
- [上游令牌提供者](https://github.com/ArchBlake/UCUModManager/blob/7187215bed8c1df8db9d2581e1e2dd88f55b9887/src/UcuModManager.Core/Nexus/NexusOAuthTokenProvider.cs)
