# network

## 职责

core 里唯一允许发起 HTTP 的模块。app 不联网，也不调用 nsh 的 fetch；所有远端访问都经过这里。

## 输入输出

- Network::new()：默认 User-Agent 为 Cuprum/<core 版本>；with_user_agent 允许调用方覆盖。
- get(url, etag, last_modified, max_bytes) -> Fetch：
  - 返回 Fetched { body, etag, last_modified }，或 304 时返回 NotModified。
  - 有 ETag / Last-Modified 时自动带 If-None-Match / If-Modified-Since。
- get_with_headers(url, headers, max_bytes) -> Fetch：与 get 相同的响应处理，额外带调用方给的头（例如 GitHub API 认证头）；头名/头值在发请求前校验，错误只带头名。
- post_json_with_headers(url, headers, body, max_bytes) / patch_json_with_headers(url, headers, body, max_bytes) -> Fetch：发送 JSON 请求体并附带调用方请求头，用于 GitHub OAuth Device Flow 与 Gists API。
- download(url, destination, max_bytes) -> 写入字节数；download_with_timeout 允许调用方覆盖单次超时：
  - 先写同目录的隐藏临时文件，成功后 rename 到 destination；中途失败删除临时文件。
  - destination 已存在时直接报错，不覆盖。
- download_with_progress / download_with_timeout_progress 是同一流程的带进度版本：按 32 KiB 分块读取，每写完一块回调一次 `DownloadProgress { written, total }`。`written` 是已落盘字节数（逐块增长），`total` 取响应头 Content-Length，服务器不给时为 None。旧的两个下载方法保留原签名，内部以空回调委托给带进度版本。
- HttpState 由调用方（metadata）持久化；本模块只收发头部。
- is_https_url(value)：给需要校验远端链接的调用方用的只读判断，规则与请求地址一致（https、无凭据）。

## 安全与网络规则

- 只允许 https；拒绝带用户名或密码的 URL；重定向同样只允许 https、无凭据、最多 3 次。
- 连接超时 10 秒，单次请求总超时 15 秒（下载由调用方传入总超时上限）。
- 响应体有上限：调用方给 max_bytes；超过 Content-Length 或实际读取字节数都报 TooLarge。
- 不保存 cookie，普通请求不自动重试，不跟随非 https 重定向，不把响应头写日志。
- 所有远端内容仍是不可信输入；本模块只负责传输，不解析、不执行。
- `network/release.rs` 仅在调用方启用时为带 64 位 SHA-256 的公开 GitHub Release 资产以及公开 GitHub 原始文件（`raw.githubusercontent.com/<owner>/<repo>/<ref>/...` 与 `github.com/<owner>/<repo>/raw/<ref>/...`，允许 `.zip`/`.7z`/`.rar`/`.dll`/`.json`/`.cfg`/`.toml`/`.png`/`.ogg`/`.wav`，拒绝 `.exe` 等未授权类型、查询参数、片段与路径穿越转义）提供 GH-Proxy 优先线路（`public_raw_github_url`、`get_raw_github`、`get_raw_github_conditional`、`download_release`）。开启后先用独立客户端匿名请求 `https://gh-proxy.org/<原始地址>`，不转发签名重定向、参数或认证头（`get_raw_github` 仅允许 `Cache-Control: no-cache`，`get_raw_github_conditional` 仅转发 `If-None-Match` / `If-Modified-Since`）；仅在连接失败（含 `is_connect`、`UnexpectedEof`、`BrokenPipe`、DNS 错误）、超时、HTTP 429 或 5xx 且未取消时回退直连，其余状态码（如 403/404）、本地写盘错误（`NetworkError::Io`）、`TooLarge` 与 `Interrupted` 不触发回退。
- `Network::cur_source(url, direct)` 为 CUR v3 来源下载和第三方 CUR v3 仓库抓取构造受限客户端：按 `cur::hosts` 执行分层主机白名单（Tier 1 内置平台、Tier 2 公开外部 HTTPS 仅允许同域最多 3 跳重定向、硬拦截 Nexus CDN 与非公开主机）。Tier 1 主机跳过本地预检以兼容系统代理、Fake-IP 与 GH-Proxy 回退；Tier 2 外部主机在发请求前同步校验 DNS 解析结果不含回环、私网、链路本地、CGNAT 或保留 IP，并通过 `resolve_to_addrs` 固定已校验公网地址防 DNS 重绑定。
- GitHub API 请求只允许在 `api.github.com` 上重定向。

## 边界与失败模式

- 不做认证、不保存凭据；需要认证头的调用方（如 `github_gist`）通过 `*_with_headers` 显式传入，凭据由 `secret_store` 读取。
- `Network` 的 API 是阻塞的；调用方（Hub / worker）负责把它放到阻塞池或后台线程，UI 线程不得直接调用。
- download 先校验 URL 与目标不存在，收到 `200 OK` 并通过 `Content-Length` 预检后才在目标同目录创建 `.part` 临时文件（与目标在同一文件系统，保证 rename 原子；写盘失败归为 `NetworkError::Io`）；Windows 上 rename 不覆盖已存在目标，因此先检查 destination.exists()。
- 进度回调在发起下载的阻塞线程上同步执行，一块一次；它不改变超时、大小上限与临时文件语义，失败时不会再补发收尾回调，也不能据此判断成功。回调里不要做阻塞 IO 或长时间持锁，否则直接拖慢传输。
- 网络错误不吞：InvalidUrl / InsecureUrl / UrlHasCredentials / Request / HttpStatus / TooLarge / DestinationExists / Io / Read。
- 本模块不读取设置、不决定缓存策略、不选择下载目录；这些属于调用方。

## 常量出处

超时与 UA 见 docs/FEATURES.md U8 与上游 UniversalMetadataService.cs / HubConfigService.cs；重定向上限与 https 校验见 docs/FEATURES.md U8。分块 32 KiB（`DOWNLOAD_CHUNK_BYTES`）只决定回调频率，不改变传输语义。

联合升级可将取消标志传入下载，在读块边界停止并沿用现有临时下载清理；阻塞网络读仍受请求超时约束。未使用 HTTP Range。已完整验证入库的包由联合执行器维护独立验证记录，重试时核对完整 Store 清单后复用。
