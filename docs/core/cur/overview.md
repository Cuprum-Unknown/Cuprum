# CUR 社区包

Cuprum-Store 的 `cur/index.json` 提供版本化的静态索引。测试期间仅列出 `cur:cuprum/cuprumbridge`，旧 GitHub 清单 `manifest.json` 暂无条目。发布者在项目的 `cuprum.toml` 维护包信息，索引单独记录 ZIP URL、SHA-256、发布时间及撤销状态。使用 `cur:<namespace>/<name>` 表示公开身份，包含命名空间的 Store ID 用于既有的单段路径布局。版本发布后保持不可变。

首版使用精确的 `cur:namespace/name@version` 依赖。显式请求始终匹配实际包身份。只有已启用、明确安装或本次明确请求的包可通过 `provides` 满足别名依赖。`conflicts` 为互斥的实际包 ID。预览记录实际选定的提供者，切换档案或停用依赖前也检验保存的包约束。

在 CUR 页点击「加载社区包」，选择版本后查看任务中心。预览只读取索引和活动档案。用户确认后，事务锁内复核档案并重新拉取索引，将公开 GitHub Release ZIP 下载至独立暂存目录，核对 SHA-256 后按现有安全归档逻辑解包。载荷采用 `BepInEx/plugins/` 布局。完整目标档案使用既有 Store、运行快照和 Doorstop 切换路径。已安装运行目录中的配置和 patchers 沿用现有复制流程。包内配置默认值及预加载 patcher 的部署留待后续。当前索引内存保存，安装确认需要联网。

索引 `schema_version = 1`。每个 `releases` 项由 `package` 与 `publication` 组成。项目的 TOML `[package]` 经发布工具转成索引中的 `package`。命名空间和包名各最多 48 个 ASCII 小写字母、数字或内部连字符。版本使用三个无前导零的整数。类别支持 `mod`、`patch`、`fork`。GitHub Release URL、摘要和发布时间来自 `publication`。撤销后禁止请求该发布版本，现有档案仍可使用已安装的版本。ZIP 中可携带清单用于分发留档，桌面本地导入目前仍走现有本地包流程。

CuprumBridge 兼容既有的双 DLL ZIP。导入时核对插件 GUID、包版本与 Bridge 协议，继续部署到 `Plugins/CuprumBridge`，联机组件卡片按原路径识别。测试安装使用无 Bridge 的独立档案，已有其他来源占用该位置时安装中止。

真实发布包的回归测试在临时档案里运行。将 `CUPRUM_CUR_TEST_INDEX` 和 `CUPRUM_CUR_TEST_ZIP` 设为测试索引和 ZIP 的本地路径，然后运行 `cargo test --locked -p cuprum-core --lib installs_the_published_bridge_as_the_only_test_package -- --ignored`。普通测试无需联网。
