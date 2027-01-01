# CUR 社区包

联合安装只在严格求解无解后尝试保留已启用的同源模组依赖版本，要求用户在预览中确认。宿主与协议版本不适用，详见[事务规则](../transactions/overview.md)。

## 统一 CUR v3 声明式配方与快照

官方仓库（`Cuprum-Store`）、本地配方与只读第三方 CUR 仓库共用**同一套 CUR v3 模型、解析器、求解器与部署管线**，不再保留旧 v2 索引路径：

- **统一静态仓库格式（[repo.rs](../../../crates/core/src/cur/repo.rs)）**：
  - 官方仓库固定读取 `cur-v3` 分支的 `cur/v3/catalog.json`（`schema_version: 3`、`revision` 40 位小写 Git 提交 SHA、`packages` 按 ID 排序，每项含 `id`/`name`/`kind`/`latest_version`/`summary`/`tags`/`sha256`），分片按不可变提交固定在 `https://raw.githubusercontent.com/Cuprum-Unknown/Cuprum-Store/<revision>/cur/v3/packages/<ns>/<name>.json`（`schema_version: 3`、`id`、`recipes`）。本地缓存为 `Cache/CurCatalog-v3.json`。
  - 第三方只读源在设置中配置 `(id, catalogUrl)`，缓存为 `Cache/CurCatalog-v3-<id>.json`，分片派生自同域 `<base>/packages/<ns>/<name>.json`。解析强制要求目录与分片内所有包 ID 归属 `cur:<id>/<ns>/<name>`，拒绝冒充官方包、其他源或系统版本，任一第三方源异常完全隔离。
  - 目录与单包分片各上限 2 MiB；浏览只拉目录，展开详情或预览时才按需拉分片；安装确认在锁内重新获取在线目录、重求解并比对完整计划。
- **命名空间与 Store 隔离**：官方包使用 `cur:<ns>/<name>`（Store ID `cur.<ns>.<name>`，Bridge 保留 `CuprumBridge`）；第三方源使用 3 段 `cur:<repo>/<ns>/<name>`（Store ID `cur.<repo>.<ns>.<name>`，禁用保留名 `official`、`local`）；本地配方固定使用 `cur:local/<ns>/<name>`（Store ID `cur.local.<ns>.<name>`）。所有段仅限 `[a-z0-9]` 首尾与内部 `-`，最长 48 字节。
- **版本号与打包修订（`revision` / `pkgrel`）**：上游版本沿用三段无前导零数字 `major.minor.patch`，可选 `revision >= 1`（缺省 `1`）。规范化版本键在 `revision == 1` 时为 `x.y.z`，`revision > 1` 时为 `x.y.z-r`（例如 `1.4.0-2`）。CUR 版本比较按 `(major, minor, patch, revision)` 排序（`1.4.0-2 > 1.4.0`），不误用 SemVer 预发布序。依赖范围比较上游三元组，精确锁定 `@x.y.z-r` 匹配指定修订。
- **载荷类型（`kind`）与目标域（`target`）**：`kind` 支持 `mod`、`patch`、`fork`（必填 `fork_of`）、`assets`（纯资源，禁止 `.dll`/`.exe`）、`localization`（顶层合法翻译 JSON）、`metapack`（零源文件与零安装规则，纯依赖集合，不落空 Store 载荷目录）。`install` 目标域涵盖 `plugins`（可选单段安全 `directory` 覆盖 `Plugins/` 目录名）、`patchers`、`config`（`policy: preserve`）、`sprites`、`lang`。
- **多源与分级主机信任**：每个非元包声明 1–16 个 `sources`（`archive`: `zip`/`7z`/`rar`；`file`: 单文件），强制 64 位小写 `sha256`。`origin` 支持 `https`（禁止凭据、非默认端口、`?query`、`#fragment`、IP 字面量及解析至内网/回环/链路本地地址防 SSRF，并硬性拦截 Nexus 直链 CDN）与 `manual`（不自动下载，由用户按公开 `page_url` 获取本地文件后核对 `sha256`）。Tier 1 内置白名单主机为 `github.com`（→ `release-assets.githubusercontent.com`）、`raw.githubusercontent.com`、现行 Thunderstore CDN、`gitlab.com`、`codeberg.org`；其余公网 HTTPS 归为 Tier 2，仅允许同主机重定向（≤3 跳），任务中心须显式高亮全部 Tier 2 域名并绑定至事务确认。
- **声明式文件级组装（[assemble.rs](../../../crates/core/src/cur/assemble.rs)）**：纯声明式、零脚本执行，按声明顺序求值 `strip_prefix`、`include`/`exclude`（最小安全 `/` 分段通配子集：独占段 `**` 与段内 `*`）、`into`、`rename`（精确命中 1 个文件）、`on_conflict`（`error` 或同配方内显式 `replace`）、`optional`（默认 `false`）。输出前执行目标域安全检查（禁可执行文件进入非代码域、PE `.dll` 校验及全目标域忽略大小写路径冲突检测）。
- **本地配方、跨源求解与多目标部署**：支持离线加载本地 TOML 或 JSON 配方，与官方及第三方源共用同一套 Resolvo 求解、任务中心审阅与 Profile v2 原子发布。支持跨源 `thunderstore:<Namespace>-<Name>` 依赖与冲突、`bepinex`/`cuprum`/`cuprum-bridge-protocol` 虚拟能力检查、`optdepends` 可选依赖与显式 `replaces` 替换。`StoreEntry` `layout_version: 2` 承接 `plugins`、`patchers`（运行目录内隔离部署）、`config`（`cur-targets.json` 记录基线摘要，保留用户改动并写出 `.cur-new`）、`sprites`（部署至 `CustomSprites`）与 `lang`（释放部署锁后走既有 `Localizations.json` 零售版翻译事务）。

## CuprumBridge 与历史迁移

CuprumBridge 0.1.1 / 0.1.2 / 0.1.3 已全部迁移至 `Cuprum-Store` 的 `cur/packages/cuprum/cuprumbridge/*.toml`（CUR v3 配方，`strip_prefix = "CuprumBridge"`、`directory = "CuprumBridge"`）。导入 `cur:cuprum/cuprumbridge` 时额外校验双 DLL 布局、插件 GUID、版本与 Bridge 协议主版本号（`PROTO_MAJOR`）。已启用的历史 `cuprum:bridge` 来源仍可通过明确请求较新版进行事务替换；同源显式升级预检仅忽略旧版本自身失配的宿主/协议约束。

## `.cupkg` 锁定版本暂存

Hub 的在线补齐适配器（[cupkg.rs](../../../crates/core/src/hub/cur/cupkg.rs)）接受精确的官方 `cur:<namespace>/<name>` 与版本键。它从 `raw.githubusercontent.com` 获取官方 v3 目录与该不可变修订的分包分片（启用 GH-Proxy 时优先经 `gh-proxy.org` 并可在失败时回退直连），校验分片 SHA-256 并排除已撤销配方，核对 `depends`/`provides`/`conflicts` 与锁定声明一致；对 `https` 来源按 `Network::cur_source(url, true)` 下载（`github.com` 与 `raw.githubusercontent.com` 可按设置走[GH-Proxy 优先线路](../network/overview.md)）并经 `assemble` 校验导入调用方的临时 Store，不改写浏览缓存或活动档案。需要 `manual` 来源的锁定配方报错提示需单独提供文件。

## 可选元包：本地 `.cupkg` 快照

[metapack](../../../crates/core/src/cur/metapack.rs) 只读用户已下载到本地的独立 JSON 索引和同目录的[纯 v3 JSON 清单](../profiles/cupkg.md)，不联网读取，不入 Store、不部署。索引和所选清单各限 2 MiB，拒绝符号链接、Windows 重解析点及多重硬链接。

## 配方装配与纯脚本模组

[assemble](../../../crates/core/src/cur/assemble.rs) 对 `mod` / `patch` / `fork` 校验 `plugins` 或 `patchers` 中至少包含一个 `.dll`、`.lua` 或 `.js` 入口（以支持 Bark 纯脚本模组）；凡包含 `.dll` 仍强制核对 Windows PE `MZ` 头。`assets` 继续禁止 `.dll` 及常见可执行扩展名；`localization` 仅允许单个顶层 `.json` 并经 CUR 事务或 `.cupkg` 导入原地安装/更新至 `Lang/`。

## Markdown 描述与图片加载

可选的 `package.description` 为最大 16 KiB UTF-8 Markdown 字符串。GUI 使用 NSH TextView 展示，不执行脚本或 CSS，链接仅经 HTTPS 浏览器入口打开。图片默认折叠，点击后才经 core 网络层从 `raw.githubusercontent.com` 加载 PNG（启用 GH-Proxy 时优先经 `gh-proxy.org`，失败时回退直连；最大 2 MiB、2048×2048），缓存于 `CurDescriptionImages`（最多 64 文件）。
