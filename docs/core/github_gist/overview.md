# github_gist（GitHub OAuth 与 Secret Gist 档案备份）

## 职责

提供无后端、无 `client_secret` 的 GitHub OAuth 2.0 Device Flow（RFC 8628，仅申请 `gist` 权限），并在用户私密（`public: false`）GitHub Gist 中备份、列出、恢复与删除便携纯 JSON `.cupkg` 档案清单。不备份 `Settings.json` 或本地凭据。 [入口](../../../crates/core/src/github_gist.rs)

## 模块

| 文件 | 职责 |
|---|---|
| [auth.rs](../../../crates/core/src/github_gist/auth.rs) | Device Flow 请求/轮询、`GET /user` 账号识别、基于 `SecretStore` 的 `GithubOAuth.dat` / `GithubOAuth.key` 存储与 `GithubGistState.json` 元数据状态 |
| [gist.rs](../../../crates/core/src/github_gist/gist.rs) | Secret Gist 发现/创建/读写、`cuprum-backup-index.json` 索引管理、单档案 `.cupkg` 读写、文件名净化与 SHA-256 校验 |
| [hub/github_gist.rs](../../../crates/core/src/hub/github_gist.rs) | `Hub` 对外接口：`github_status`、`github_start_device_flow`、`github_poll_device_flow`、`github_complete_login`、`github_logout`、`gist_list_backups`、`gist_backup_profile`、`gist_prepare_restore`、`gist_delete_backup` |

## 凭据与安全边界

- 仅使用公开 OAuth App `Client ID`（`DEFAULT_CLIENT_ID`，支持编译期或运行期通过 `CUPRUM_GITHUB_CLIENT_ID` 覆盖）；Device Flow 不需要、也不在客户端保存任何 `client_secret`。
- OAuth 令牌经 `core::secret_store::SecretStore` 加密保存在 `<appdata>/GithubOAuth.dat` + `GithubOAuth.key`；登录用户名与绑定的 `gist_id` 保存在 `<appdata>/GithubGistState.json`。
- 请求主机白名单严格限定为 `github.com`（Device Flow）、`api.github.com`（User/Gists API）与 `gist.githubusercontent.com`（截断文件拉取）；校验 URL 协议与主机，不记录或回显令牌。
- Gist 始终以 `public: false` 创建；恢复下载后先校验索引记录的 SHA-256，再写入 `<appdata>/Cache/GistRestore/<stem>.cupkg` 并交由既有 `.cupkg` 预览导入流程（需要用户确认），不直接覆盖本地档案或游戏目录。
- 登出仅删除本地令牌与 `GithubGistState.json`，不删除远端 Gist 中的备份文件。
