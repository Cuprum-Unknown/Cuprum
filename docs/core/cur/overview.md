# CUR 社区包

## v2 静态快照

作者继续在项目维护 `cuprum.toml`。发布工具生成原有 `package` + `publication` 记录，新增 `cur/packages/<namespace>/<name>/<version>.json`；已入库的发布文件不改写、不删除。撤销单独新增同目录 `<version>.revoked.json`（仅 `revoked_at`）。首次把 v1 全部版本与撤销记录原样迁入，之后旧 `cur/index.json` 保持冻结。

Store CI 从这些源记录生成目录和分包索引。`cur-v2` 生成分支的 `cur/v2/catalog.json` 含 `schema_version: 2`、`revision`（40 位小写 Git 提交 ID）及 `packages`（按 ID 排序的 `{id, name, category, latest_version, sha256}`，`latest_version` 为最新未撤销版本或 null）。每包内容在该不可变提交的 `cur/v2/packages/<namespace>/<name>.json`（`{schema_version: 2, id, releases}`，沿用发布字段）；摘要是该文件原始字节的 SHA-256。客户端由已校验的 ID 与提交自行构造官方地址，不跟随任意索引链接。分支仅快进，先提交分包文件再写引用该提交的目录，一次推送。目录与单包索引各最多 2 MiB。

浏览全局目录即可；查看版本、检查相关更新或预览安装时才读相关包。求解只用同一个修订，精确根请求及依赖通过 Resolvo 一起求解；仍不自动安装声明 `provides` 的任意第三方包。分包下载、摘要校验或解析失败，不能伪装成不存在的包或无兼容版本。持久缓存只用作离线浏览；安装确认必须获取新目录、用同一新修订重求解并复核已确认计划，撤销或选中发布变化时停止。现有 Profile 和 Store 格式不变。

首次上线先由维护者在 Store 的 `main` 手动发布 v2 快照并验证目录和分包，再分发使用 v2 的客户端。v2 客户端不回退到 v1。冻结的 v1 入口不会收到后续版本或撤销，仍使用 v1 的客户端应升级。

## 发布与部署规则

旧 GitHub 清单 `manifest.json` 暂无条目。公开包用 `cur:<namespace>/<name>` 表示，包含命名空间的 Store ID 用于既有单段路径布局。版本发布后保持不可变。

`dependencies` 支持 `cur:namespace/name`（任意版本）、`cur:namespace/name@1.2.0`（精确版本），以及 `cur:namespace/name>=1.2.0,<2.0.0` 等范围。允许 `=`, `<`, `<=`, `>`, `>=`；逗号连接的比较须同时满足，不允许空白、`^`、`~` 或 `||`。显式安装/更新仍指定实际包及精确版本。只有已启用且明确安装或本次明确请求的包可通过精确的 CUR `provides`（`cur:namespace/name@version`）满足别名依赖。`conflicts` 仍按实际包 ID 匹配。档案保存实际包的精确版本及依赖声明，切档或停用前按同一规则复核。

依赖还可使用 `cuprum` 与 `cuprum-bridge-protocol`。前者来自 Cuprum 的构建版本数字三元组，后者来自编译进宿主的协议 `major.minor.0`。它们只参与匹配，不产生 Store、档案条目或安装、删除、升级动作，也不能由社区包冒充。比范围语法更早的客户端会拒绝含新语法的 v1 索引。

选择版本后在任务中心查看预览。预览读取索引和活动档案，不写部署。用户确认后，事务锁内复核档案及索引，从公开 GitHub Release 下载 ZIP 至独立暂存目录，核对 SHA-256 后按现有安全归档逻辑解包。载荷采用 `BepInEx/plugins/` 布局。完整目标档案使用既有 Store、运行快照和 Doorstop 切换路径。已安装运行目录中的配置和 patchers 沿用现有复制流程。包内配置默认值及预加载 patcher 的部署留待后续。

v1 与 v2 每个 `releases` 项都由 `package` 与 `publication` 组成。项目的 TOML `[package]` 经发布工具转成索引中的 `package`。命名空间和包名各最多 48 个 ASCII 小写字母、数字或内部连字符。版本使用三个无前导零的整数。类别支持 `mod`、`patch`、`fork`。GitHub Release URL、摘要和发布时间来自 `publication`。撤销后禁止请求该发布版本，现有档案仍可使用已安装的版本。ZIP 中可携带清单用于分发留档，桌面本地导入目前仍走现有本地包流程。

CuprumBridge 兼容既有的双 DLL ZIP。导入时核对插件 GUID、包版本与 Bridge 协议，继续部署到 `Plugins/CuprumBridge`，联机组件卡片按原路径识别。测试安装使用无 Bridge 的独立档案，已有其他来源占用该位置时安装中止。

真实发布包的回归测试在临时档案运行。将 `CUPRUM_CUR_TEST_SNAPSHOT` 指向 Store 发布工具生成的 `cur/v2` 目录（需含目录与分包），`CUPRUM_CUR_TEST_ZIP` 指向 CuprumBridge 0.1.2 ZIP，再运行 `cargo test --locked -p cuprum-core --lib installs_bridge_from_a_store_generated_v2_snapshot -- --ignored`。普通测试无需联网。

可选的 `package.description` 是最大 16 KiB UTF-8 的 Markdown 字符串（允许换行、制表符）。旧索引可省略。GUI 使用 NSH TextView，HTML 按文字显示，不执行脚本或 CSS；仅通过既有 HTTPS 外部链接入口打开链接。描述折叠时不加载图片，点击图片加载按钮才通过 core 网络层获取。当前图片限制为 raw.githubusercontent.com 的 PNG，无凭据、查询、片段或非默认端口；同主机 HTTPS 重定向，最大 2 MiB、2048×2048。应用自有 CurDescriptionImages 缓存最多 64 个文件，满时拒绝新增；加载或解码失败保留替代文字。此限制不影响包安装。

Bridge 源码及构建独立迁移至 [CuprumBridge](https://github.com/Cuprum-Unknown/CuprumBridge)。包 ID 不变，桌面安装入口复用 CUR 事务预览；下载后读 DLL 元数据检查 major 相同且 minor 不低于宿主，不新增索引字段。已启用的历史 `cuprum:bridge` 来源可通过明确请求较新版进行事务替换，其他来源和同版本迁移仍拒绝；旧发布记录不可变。
