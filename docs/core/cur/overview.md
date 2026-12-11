# CUR 社区包

Cuprum-Store 的 `cur/index.json` 提供版本化的静态索引。测试期间仅列出 `cur:cuprum/cuprumbridge`，旧 GitHub 清单 `manifest.json` 暂无条目。发布者在项目的 `cuprum.toml` 维护包信息，索引单独记录 ZIP URL、SHA-256、发布时间及撤销状态。使用 `cur:<namespace>/<name>` 表示公开身份，包含命名空间的 Store ID 用于既有的单段路径布局。版本发布后保持不可变。

`dependencies` 支持 `cur:namespace/name`（任意版本）、`cur:namespace/name@1.2.0`（精确版本），以及 `cur:namespace/name>=1.2.0,<2.0.0` 等范围。允许 `=`, `<`, `<=`, `>`, `>=`；逗号连接的比较须同时满足，不允许空白、`^`、`~` 或 `||`。显式安装/更新仍指定实际包及精确版本。只有已启用且明确安装或本次明确请求的包可通过精确的 CUR `provides`（`cur:namespace/name@version`）满足别名依赖。`conflicts` 仍按实际包 ID 匹配。档案保存实际包的精确版本及依赖声明，切档或停用前按同一规则复核。

依赖还可使用 `cuprum` 与 `cuprum-bridge-protocol`。前者来自 Cuprum 的构建版本数字三元组，后者来自编译进宿主的协议 `major.minor.0`。它们只参与匹配，不产生 Store、档案条目或安装、删除、升级动作，也不能由社区包冒充。旧客户端会拒绝含新语法的 v1 索引，应在客户端升级后再发布使用新语法的条目。

进入 CUR 页后自动加载社区包索引，成功后在本次运行中复用，也可点击「刷新社区包」。选择版本后在任务中心查看预览。预览只读取索引和活动档案。用户确认后，事务锁内复核档案并重新拉取索引，将公开 GitHub Release ZIP 下载至独立暂存目录，核对 SHA-256 后按现有安全归档逻辑解包。载荷采用 `BepInEx/plugins/` 布局。完整目标档案使用既有 Store、运行快照和 Doorstop 切换路径。已安装运行目录中的配置和 patchers 沿用现有复制流程。包内配置默认值及预加载 patcher 的部署留待后续。当前索引内存保存，安装确认需要联网。

索引 `schema_version = 1`。每个 `releases` 项由 `package` 与 `publication` 组成。项目的 TOML `[package]` 经发布工具转成索引中的 `package`。命名空间和包名各最多 48 个 ASCII 小写字母、数字或内部连字符。版本使用三个无前导零的整数。类别支持 `mod`、`patch`、`fork`。GitHub Release URL、摘要和发布时间来自 `publication`。撤销后禁止请求该发布版本，现有档案仍可使用已安装的版本。ZIP 中可携带清单用于分发留档，桌面本地导入目前仍走现有本地包流程。

CuprumBridge 兼容既有的双 DLL ZIP。导入时核对插件 GUID、包版本与 Bridge 协议，继续部署到 `Plugins/CuprumBridge`，联机组件卡片按原路径识别。测试安装使用无 Bridge 的独立档案，已有其他来源占用该位置时安装中止。

真实发布包的回归测试在临时档案里运行。将 `CUPRUM_CUR_TEST_INDEX` 和 `CUPRUM_CUR_TEST_ZIP` 设为测试索引和 ZIP 的本地路径，然后运行 `cargo test --locked -p cuprum-core --lib installs_the_published_bridge_as_the_only_test_package -- --ignored`。普通测试无需联网。

v1 可选 `package.description` 是最大 16 KiB UTF-8 的 Markdown 字符串（允许换行、制表符）。旧索引可省略。GUI 使用 NSH TextView，HTML 按文字显示，不执行脚本或 CSS；仅通过既有 HTTPS 外部链接入口打开链接。描述折叠时不加载图片，点击图片加载按钮才通过 core 网络层获取。当前图片限制为 raw.githubusercontent.com 的 PNG，无凭据、查询、片段或非默认端口；同主机 HTTPS 重定向，最大 2 MiB、2048×2048。应用自有 CurDescriptionImages 缓存最多 64 个文件，满时拒绝新增；加载或解码失败保留替代文字。此限制不影响包安装。

兼容方向：更新后的客户端可读旧 v1 索引，但旧客户端对未知字段严格拒绝，不能读取含 description 的新索引。先更新客户端，再接纳含 description 的公开索引条目。

Bridge 源码及构建独立迁移至 [CuprumBridge](https://github.com/Cuprum-Unknown/CuprumBridge)。包 ID 不变，桌面安装入口复用 CUR 事务预览；下载后读 DLL 元数据检查 major 相同且 minor 不低于宿主，不新增索引字段。已启用的历史 `cuprum:bridge` 来源可通过明确请求较新版进行事务替换，其他来源和同版本迁移仍拒绝；旧发布记录不可变。
