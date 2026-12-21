# CUR 社区包

联合安装只在严格求解无解后尝试保留已启用的同源模组依赖版本，要求用户在预览中确认。宿主与协议版本不适用，详见[事务规则](../transactions/overview.md)。

## v2 静态快照

作者继续在项目维护 `cuprum.toml`。发布工具生成原有 `package` + `publication` 记录，新增 `cur/packages/<namespace>/<name>/<version>.json`；已入库的发布文件不改写、不删除。撤销单独新增同目录 `<version>.revoked.json`（仅 `revoked_at`）。首次把 v1 全部版本与撤销记录原样迁入，之后旧 `cur/index.json` 保持冻结。

Store CI 从这些源记录生成目录和分包索引。`cur-v2` 生成分支的 `cur/v2/catalog.json` 含 `schema_version: 2`、`revision`（40 位小写 Git 提交 ID）及 `packages`（按 ID 排序的 `{id, name, category, latest_version, sha256}`，`latest_version` 为最新未撤销版本或 null）。每包内容在该不可变提交的 `cur/v2/packages/<namespace>/<name>.json`（`{schema_version: 2, id, releases}`，沿用发布字段）；摘要是该文件原始字节的 SHA-256。客户端由已校验的 ID 与提交自行构造官方地址，不跟随任意索引链接。分支仅快进，先提交分包文件再写引用该提交的目录，一次推送。目录与单包索引各最多 2 MiB。

浏览全局目录即可；查看版本、检查相关更新或预览安装时才读相关包。求解只用同一个修订，精确根请求及依赖通过 Resolvo 一起求解；仍不自动安装声明 `provides` 的任意第三方包。分包下载、摘要校验或解析失败，不能伪装成不存在的包或无兼容版本。持久缓存只用作离线浏览；安装确认必须获取新目录、用同一新修订重求解并复核已确认计划，撤销或选中发布变化时停止。现有 Profile 和 Store 格式不变。

首次上线先由维护者在 Store 的 `main` 手动发布 v2 快照并验证目录和分包，再分发使用 v2 的客户端。v2 客户端不回退到 v1。冻结的 v1 入口不会收到后续版本或撤销，仍使用 v1 的客户端应升级。

## `.cupkg` 锁定版本暂存

Hub 的在线补齐适配器只接受精确的 `cur:<namespace>/<name>` 与版本。它在线读取官方 v2 目录和该修订的单包索引，校验分包摘要并排除已撤销的发布，且要求发布的依赖及 CUR 关系与锁定声明匹配；只采用该发布指定的 GitHub Release ZIP，不读整合包提供的 URL，也不求解依赖。目录和单包索引只访问 `raw.githubusercontent.com`（同域 HTTPS 重定向）；ZIP 首跳仅为 `github.com`，其重定向仅为 `release-assets.githubusercontent.com`。补齐请求不携带凭据，禁用系统代理。索引始终直连。常规安装和整合包补齐的 ZIP 直连失败时可使用[备用线路](../github/overview.md)，仍按索引验证 SHA-256。

ZIP 遵守常规下载上限，先验证发布记录的 SHA-256，再用常规安全解包及插件载荷规则（含 Bridge 特检）。下载和解包只使用调用方提供的临时目录，不写浏览缓存；只向调用方的临时 Store 导入，返回 Store ID，不部署或改档案。

## 可选元包：本地快照

[metapack](../../../crates/core/src/cur/metapack.rs) 只读用户已下载到本地的独立 JSON 索引和同目录的[纯 JSON 清单](../profiles/cupkg.md)。CUR 校验版本、撤销、文件范围与原始字节摘要，纯 JSON 和无内嵌规则由整合包模块校验。不改普通插件索引；索引和清单自身不联网读取，确认后可按整合包规则补齐缺项。CUR 元包只发布索引和纯 JSON 清单，不分发二进制，也不接收固实容器；元包本身不入 Store、不部署。平台专属打开与文件身份检查分别位于 `metapack_unix.rs` 和 `metapack_windows.rs`。示例索引（发布时将示意摘要换成对应文件原始字节的 SHA-256）：

```json
{
  "schema_version": 1,
  "releases": [
    {
      "id": "cur:demo/starter",
      "version": "1.0.0",
      "file": "starter-1.0.0.cupkg",
      "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
      "revoked_at": null
    }
  ]
}
```

- 沿用 CUR 的 ID、精确版本和 64 位小写十六进制摘要规则。`revoked_at` 可省略或为 null，填写 RFC 3339 时间即撤销。未知索引字段、非法记录或重复的 `ID@version`（包括已撤销记录）使整个索引无效。
- `file` 只能是单个安全文件名，限 200 字节，首字符为 ASCII 字母或数字，其余为 ASCII 字母、数字、点、短横线或下划线，后缀为 `.cupkg`。拒绝路径、URL 和设备名。索引和所选清单各沿用 CUR 的 2 MiB 上限，只读普通文件；拒绝符号链接、Windows 重解析点及多重硬链接。
- `versions` 只列索引中未撤销的版本（如 `cur:demo/starter@1.0.0`），不预读所有清单。预览、确认各调用 `read` 重读本地快照，只接受精确匹配且未撤销的版本；缺文件、摘要不符、非 v1 JSON 或声明内嵌均失败。成功返回原字节，完整清单校验与预览比对由 Hub 负责。摘要不认证发布者，旧快照不能反映仓库后续撤销。

## 发布与部署规则

CUR 不再接入旧 GitHub 模组清单。公开包用 `cur:<namespace>/<name>` 表示，包含命名空间的 Store ID 用于既有单段路径布局。版本发布后保持不可变。

`dependencies` 支持 `cur:namespace/name`（任意版本）、`cur:namespace/name@1.2.0`（精确版本），以及 `cur:namespace/name>=1.2.0,<2.0.0` 等范围。允许 `=`, `<`, `<=`, `>`, `>=`；逗号连接的比较须同时满足，不允许空白、`^`、`~` 或 `||`。显式安装/更新仍指定实际包及精确版本。只有已启用且明确安装或本次明确请求的包可通过精确的 CUR `provides`（`cur:namespace/name@version`）满足别名依赖。`conflicts` 仍按实际包 ID 匹配。档案保存实际包的精确版本及依赖声明，切档或停用前按同一规则复核。

依赖还可使用 `cuprum` 与 `cuprum-bridge-protocol`。前者来自 Cuprum 的构建版本数字三元组，后者来自编译进宿主的协议 `major.minor.0`。它们只参与匹配，不产生 Store、档案条目或安装、删除、升级动作，也不能由社区包冒充。比范围语法更早的客户端会拒绝含新语法的 v1 索引。

同源显式升级已启用的 CUR 包时，预检仅忽略该旧版本自身不满足的宿主或协议要求。其他依赖、冲突和外部证据仍须通过。原档案完整进入求解和确认比较，升级后的整个档案必须满足当前宿主约束。同版重装、降级和无关安装均不能借此绕过校验。

选择版本后在任务中心查看预览。预览读取索引和活动档案，不写部署。用户确认后，事务锁内复核档案及索引，从公开 GitHub Release 下载 ZIP 至独立暂存目录，核对 SHA-256 后按现有安全归档逻辑解包。载荷采用 `BepInEx/plugins/` 布局。完整目标档案使用既有 Store、运行快照和 Doorstop 切换路径。已安装运行目录中的配置和 patchers 沿用现有复制流程。包内配置默认值及预加载 patcher 的部署留待后续。

v1 与 v2 每个 `releases` 项都由 `package` 与 `publication` 组成。项目的 TOML `[package]` 经发布工具转成索引中的 `package`。命名空间和包名各最多 48 个 ASCII 小写字母、数字或内部连字符。版本使用三个无前导零的整数。类别支持 `mod`、`patch`、`fork`。GitHub Release URL、摘要和发布时间来自 `publication`。撤销后禁止请求该发布版本，现有档案仍可使用已安装的版本。ZIP 中可携带清单用于分发留档，桌面本地导入目前仍走现有本地包流程。

CuprumBridge 兼容既有的双 DLL ZIP。导入时核对插件 GUID、包版本与 Bridge 协议，继续部署到 `Plugins/CuprumBridge`，联机组件卡片按原路径识别。测试安装使用无 Bridge 的独立档案，已有其他来源占用该位置时安装中止。

真实发布包的回归测试在临时档案运行。将 `CUPRUM_CUR_TEST_SNAPSHOT` 指向 Store 发布工具生成的 `cur/v2` 目录（需含目录与分包），`CUPRUM_CUR_TEST_ZIP` 指向 CuprumBridge 0.1.3 ZIP，再运行 `cargo test --locked -p cuprum-core --lib installs_bridge_from_a_store_generated_v2_snapshot -- --ignored`。要验证从旧版升级，另将 `CUPRUM_CUR_TEST_INDEX` 指向同时包含 0.1.2 和 0.1.3 的本地测试索引（v1 结构），`CUPRUM_CUR_TEST_OLD_ZIP` 指向原始 0.1.2 ZIP，运行 `cargo test --locked -p cuprum-core --lib upgrades_published_bridge_with_stale_host_bound -- --ignored`。普通测试无需联网。

可选的 `package.description` 是最大 16 KiB UTF-8 的 Markdown 字符串（允许换行、制表符）。旧索引可省略。GUI 使用 NSH TextView，HTML 按文字显示，不执行脚本或 CSS；仅通过既有 HTTPS 外部链接入口打开链接。描述折叠时不加载图片，点击图片加载按钮才通过 core 网络层获取。当前图片限制为 raw.githubusercontent.com 的 PNG，无凭据、查询、片段或非默认端口；同主机 HTTPS 重定向，最大 2 MiB、2048×2048。应用自有 CurDescriptionImages 缓存最多 64 个文件，满时拒绝新增；加载或解码失败保留替代文字。此限制不影响包安装。

Bridge 0.1.3 的清单要求 `cuprum>=0.1.0` 和 `cuprum-bridge-protocol>=1.0.0,<2.0.0`。0.1.2 的已发布范围保持不变。Bridge 源码及构建独立迁移至 [CuprumBridge](https://github.com/Cuprum-Unknown/CuprumBridge)。包 ID 不变，桌面安装入口复用 CUR 事务预览；下载后从 DLL 读取协议常量，当前宿主要求 major 为 1，minor 最低为 0，无需新增索引字段。已启用的历史 `cuprum:bridge` 来源可通过明确请求较新版进行事务替换，其他来源和同版本迁移仍拒绝；旧发布记录不可变。
