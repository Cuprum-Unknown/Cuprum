# Cuprum 路线图

更新于 2026-12-31。新任务先从[功能索引](FEATURES.md)进入，具体约束随模块文档维护。旧方案和回归记录可从[归档索引](archive/README.md)查阅。

## 旧部署及废弃接口清理（已批准）

- 原先存在逐项部署、独立世代和 v2 三条写入路径。统一由 v2 发布，新建档案不接管旧文件。
- 历史来源仅供离线识别。仅恢复 v2 启停与翻译事务，Store 清理仅保护 v2 档案、运行副本和翻译引用。保留并行旧写入入口会继续承担多套校验和恢复成本。
- 移除散装 DLL 直接操作、CUH1、旧 GitHub 来源选择及废弃 API。升级说明见[中文](releases/v0.2.0-pre.2.zh-CN.md)和[英文](releases/v0.2.0-pre.2.en.md)。

## 0.2.0 发布计划

- 0.2.0-pre.1 重点验证 `.cupkg` 档案交换、切档恢复和模组浏览。
- 0.2.0-pre.2 重点验证强制安装后的档案操作、旧部署升级和 Store 清理、Thunderstore 资源目录及批量启停。
- 0.2.0-pre.3 重点验证统一 CUR v3 声明式配方、多目标域部署、本地配方与第三方只读源、Win32 安装器、Linux 安装脚本及窄窗口自适应。发布说明见[中文](releases/v0.2.0-pre.3.zh-CN.md)和[英文](releases/v0.2.0-pre.3.en.md)。
- 0.2.0-pre.4 重点验证 CUR 主从分栏工作区、游戏翻译与关于页重设、切档运行目录复用与历史 `BepInEx/core` 清理、全结构翻译覆盖率检测、CUR 下载 DNS 固定与依赖例外求解修复。发布说明见[中文](releases/v0.2.0-pre.4.zh-CN.md)和[英文](releases/v0.2.0-pre.4.en.md)；实机验收见[验证指南](TEST-PLAN.md)。
- 0.2.0 正式版（目标日期 2027-01-01）收口以上全部预览能力，并合入 UNI-HEALTH 像素终端重设（`Console` / `One Dark`）、Store 到运行目录只读硬链接、Hub 只读快照无锁后台任务、移除个人 Nexus API 直连、GitHub Secret Gist 云备份、历史遗留清理（`deployment.lock`、`CUK9`）以及 Windows 平台安全加固（`ShellExecuteW`、`same_file` 兼容、安装器按 PID 隔离进度与外置 `target-dir` 支持）。跟踪 [cupkg](https://github.com/Cuprum-Unknown/Cuprum/issues/1) 和[翻译管理](https://github.com/Cuprum-Unknown/Cuprum/issues/2)。

### `.cupkg` v3 多形态包模型、CUR 翻译闭环更新与纯脚本模组支持（已批准，破坏性变更）

- 现状：`.cupkg` v1/v2 强制每个 `entries[]` 项提供 `.dll` 插件名（`Missing plugin DLL`），且导入链路丢失 `metapack`、`no_plugin_unit` 及 Store v2 的 `layout_version`/`plugin_directory`，导致 CUR `localization`、`assets`、`metapack` 与未来的 Bark 纯脚本模组（`.lua`/`.js`）无法完整导出/导入；同时 CUR 翻译缺少来源记录与原地替换逻辑，在「游戏翻译」页无法直接检查 CUR 更新。
- 改法：① `.cupkg` 升级为 `format: 3`，**破坏性移除 v1/v2 清单兼容**（明确拒绝 `format != 3` 及未知载荷类型）；以统一 `PackageKind` 枚举（`mod` / `payload` / `metapack`，以及仅用于本地附件分组的 `localization`）与完整布局元数据表达所有包形态，CUR 翻译正常锁定在 `entries[]` 中并在导入后自动部署，不再重复出现在手工附件区；② `Localizations.json` 为受管译本记录可选 `cur_source`/`cur_version`，CUR 翻译升级原地替换旧槽位且幂等，「游戏翻译」页对接 CUR 在线更新检查；③ CUR 装配层允许 `mod`/`patch`/`fork` 以 `.lua`/`.js` 纯脚本作为有效入口（含 `.dll` 时仍强制 PE 校验）。
- 影响：旧版 v1/v2 `.cupkg` 与旧版 Secret Gist 备份需重新导出/上传；不改 Profile v2 / Store v2 磁盘格式，零新增依赖。发布说明须明确注明 `.cupkg` 破坏性变更。
- 替代：保留 v1/v2 兼容或按白名单跳过非 DLL 条目会引入历史包袱或破坏整合包完整性，均不采用。

### 原生 `BepInEx/plugins` 与 `BepInEx/config` 只读迁移及分层 TS/CUR 身份识别（已批准）

- 现状：已有手动模组的玩家在首次初始化档案或空档案时无法一键迁入原有插件与配置，易产生“模组丢失”困惑，且手动导入会丢失与 CUR / Thunderstore 正规包的身份关联。
- 改法：新增只读扫描与预览流程，收集原生 `BepInEx/plugins`（单 DLL、`.dll.disabled`、子目录，跳过符号链接与不安全路径）并提取 PE GUID、版本与 SHA-256，按置信度分级识别：强匹配（`package_identities.json` 或 Store 已有 TS/CUR）默认建议迁移、候选匹配（归一化名/DLL 茎名/元数据缓存唯一命中，CUR 优先）默认本地导入且可勾选切换、其余按 `local:` 入库；选定迁移的项走常规 CUR/TS 联合安装（不给本地 DLL 贴牌）；同时支持只读扫描与复制原生 `BepInEx/config`（新建档案复制到新运行目录并保留必要 `BepInEx.cfg` 项，导入已有档案默认仅补全缺失配置）。
- 影响：原游戏目录 `BepInEx/plugins` 与 `BepInEx/config` 全程只读零改动，不改 Profile v2 / Store v2 格式与 Resolvo 校验边界，零新增依赖。
- 替代：直接接管或原地移动原目录会破坏原版回退路径并引入旧部署双轨负担，给本地 DLL 直接贴牌伪装远程包会破坏 Store 摘要可信性，均不采用。

### 停用档案托管 / 还原原生 Doorstop 启动（已批准）

- 现状：启用档案隔离后缺少显式退出托管的安全入口，用户想切回原目录手动模组或原版 Steam 启动只能手动修改或删除 `doorstop_config.ini`。
- 改法：在 `doorstop.rs` 与 `Hub` 新增预览与执行入口（`preview_restore_native_launch` / `restore_native_launch`），持 `deployment.lock` 与 `.cuprum-doorstop.lock`，校验游戏未运行、无待恢复事务（`Toggle-v2.json`、`Localization-pending.json`）且当前 Doorstop 确由 Cuprum 托管后，优先将 `doorstop_config.ini.cuprum-original`（普通文件、非符号链接）原子写回并删除备份，无备份时仅改回 `[General]` 的 `target_assembly = BepInEx\core\BepInEx.Preloader.dll`（UTF-16 LE BOM 原子写回），最后清理锁文件。
- 影响：可随时无损退回原生启动，不删除任何档案、Store、DevMods 或游戏目录文件，再次激活任意档案即可切回托管；零新增依赖。
- 替代：直接删除 `doorstop_config.ini` 会使原生 BepInEx 无法加载，要求用户验证或重装游戏成本过高，均不采用。

### 按档案独立管理的开发者模组（已批准）

- 现状：普通受管模组经 Store v2 不可变入库、只读硬链接部署并受 Resolvo 严格依赖与漂移校验约束，开发者高频编译覆盖测试 DLL 流程繁琐且易被阻断。
- 改法：在 `Settings` 增加默认关闭的 `developerMode` 总开关；每个档案拥有独立可写目录 `<appdata>/DevMods/<profileId>/`，在 `ProfileV2` 增加可选字段 `devMods: Vec<DevModEntry>`（`schemaVersion` 仍为 2）、在 `Generation` 增加可选字段 `devTargets: Vec<String>`；构建运行目录时先部署 `entries[]`，再将启用的 `devMods[]` 以可写独立副本叠加覆盖（先移除同名原目标以免写穿 Store 硬链接）；支持界面导入覆盖（`.dll`/`.zip`/`.7z`/`.rar`）与打开目录手改后同步；`devMods` 不进入 `CandidateUniverse`（豁免 Resolvo 与严格依赖/冲突检查），校验/启停/卸载对 `devTargets` 仅核对路径安全并跳过摘要漂移阻断；删除档案同步清理 `DevMods/<profileId>/`，`.cupkg` 导出不打包 `devMods`。
- 影响：普通玩家零干扰，开发者可高频覆盖测试且不破坏 Store 不可变性与普通模组严格校验；不升 `Profiles-v2.json` 版本，零新增依赖。
- 替代：放宽 Store 硬链接或全局关闭依赖/漂移校验会破坏普通模组一致性，在原游戏 `BepInEx/plugins` 开发则无法按档案隔离环境，均不采用。

### Bridge v1.1 实时 BepInEx 日志与开发者模式日志页（已批准）

- 现状：开发者排查模组报错需反复切出游戏翻看 `BepInEx/LogOutput.log`，既无实时流也缺少级别/来源/堆栈高亮与筛选；同时旧版已安装页将常规模组、开发者模组与 `CuprumBridge` 混排且噪音偏高。
- 改法：① Bridge 线协议次版本升至 `1.1`（向后兼容 `1.0`），经 `hello`/`hello.ok` 协商 `caps: ["logs.v1"]`，新增只读命令 `logs.tail`（`Policy::Read`，命令表 15 → 16）与上行事件 `evt: logs.batch`；② 游戏侧保持双 DLL 布局（不引入 `patchers/`），`CuprumBridge.Plugin` 声明对 `net.cucorelib` 与 `CasualtiesMP` 的 `SoftDependency`，在静态构造器与 `Awake` 首行幂等挂载 `ILogListener` 并只读回填前置 `LogOutput.log`（4096 环形缓冲，后台推流不阻塞主线程）；③ 宿主新增 `bridge/logs.rs` 环形缓冲 `BridgeLogBuffer`（5000 条，按 `seq` 去重保序，游戏退出后保留至新会话或清空），桌面端在开发者模式下新增侧栏「BepInEx 日志」实时高亮页，已安装页改用分段 Tab 拆分为「模组 / 开发者模组 / 组件」。
- 影响：旧版 `1.0` `CuprumBridge` 无损兼容（日志页提示升级）；单条 ≤ 4 KiB、单批 ≤ 64 条，不改双 DLL 安装与 CUR 打包规则；零新增第三方依赖。
- 替代：引入 `BepInEx/patchers/` 第三颗 DLL 会扩大安装与打包边界；仅轮询磁盘 `LogOutput.log` 无法拿到实时结构化事件且跨 Wine/Proton 文件锁脆弱，均不采用。

### Hub 只读快照与无锁后台网络/部署（已实现）

- 现状：`crates/app` 多个后台下载与联网 worker 在整个 HTTP/解包/部署期间持有 `Arc<Mutex<Hub>>`，导致下载期间界面点击切主题、切语言、保存设置、打开链接等同步 `self.hub()` 操作冻结 UI 线程。
- 改法：`Hub` 提供微秒级只读快照 `Hub::snapshot(&self) -> HubContext`（`Arc` 共享 `Logs`/`Catalogs`/`SourceManifest`/`MetadataMod` 与克隆 `Settings`/`Store`/`Network`/`Nexus`，且通过只读 `Deref<Target = Hub>` 在编译期禁止快照调用 `&mut Hub`）；元数据刷新拆为锁外 `fetch_metadata(&self)` 与短持锁 `commit_metadata(&mut self)`；UI 后台网络/下载/部署 worker 统一改为先取快照放锁再执行。
- 影响：消除下载和联网期间的 UI 冻结，不引入额外互斥锁或死锁风险，不改变 `deployment_lock()` 文件锁、确认复核或既有公开接口。
- 替代：换用 `RwLock<Hub>` 会在长读锁期间阻塞 UI 写锁，拆分多把细粒度锁风险过高且易引入锁顺序问题，均不采用。

### 移除个人 Nexus API 直连并接入 GitHub Gist 档案云备份（已实现，0.2.0）

- 现状：公开版本依赖用户粘贴个人 Nexus API Key 直连下载不符合 Nexus API 可接受使用政策；同时档案换机或重装只能手动导出 `.cupkg` 文件。
- 改法：① 移除 `api.nexusmods.com` 个人 Key 存取/校验、直连下载与 Nexus 批量直连队列，保留只读社区目录浏览、普通浏览器打开 Nexus 下载页（`?tab=files`）和本地归档导入；② 在 `crates/core` 新增基于现有 `Network` 与本机 AES-256-GCM 封装的 GitHub OAuth Device Flow（仅申请最小 `gist` 权限、无 client secret）与私密 Secret Gist 备份服务，将每个档案导出为纯 JSON `.cupkg` 清单存入单份私密 Gist（绝不上传二进制模组与本机路径），恢复时下载清单并直接进入既有 `.cupkg` 导入预览与在线补齐流程。
- 影响：0.2.0 在 Nexus 侧零合规风险；档案支持显式云备份、列出、恢复与删除，零新增外部依赖，复用全套 `.cupkg` 与 Profile v2 校验边界。
- 替代：维持个人 Nexus API Key 不合规；申请 Nexus OAuth 排期与审批成本高，延后另议；用私有 Git 仓库做备份需申请过宽的 `repo` 权限，不采用。

## 档案 v2 增量启停（已实现，待实机验收）

- 改动前，一个 9 字节测试插件切换状态也会重新部署其余 32 个包、加载器和配置。仅优化校验后，耗时仍随全部模组体积增长。
- Linux/Btrfs 开发构建对照，同等 SHA-256 编译设置，32 个包各含 4 × 64 KiB 资源，切换另一小插件。新旧交替各 4 轮，每轮 4 次，含列表重扫的中位耗时为 438.6 ms → 112.6 ms。单独连续启停 16 次仍只有一份运行资源，不保留启停历史清单。
- 同档案仅启停时保留当前运行目录，将变更单元在 Plugins 与同卷停用区之间移动；未部署过的版本从 Store 校验后补建。批量操作一次提交，状态相同时直接返回。
- 保持游戏关闭、部署锁、依赖、GUID、身份、路径和冲突检查；未改动的模组不重复复制。保留整包改写检测，优先保证一致性。
- 在首次移动前记录前后清单及操作，成功后移除恢复记录，只有安装组合变化才提供部署回滚。中断按提交状态恢复，无法判定时停止；启动前检查未完成操作。外部 Steam 直接启动不受应用锁约束，需验证切换窗口。
- 替代：继续发布完整独立目录，保留 Doorstop 单点切换；不引入中途可见的半完成状态，但每次仍复制所有启用的模组。

## 档案 v2 运行目录与模组数据（已实现，待实机验收）

- 改动前，每次构建保留完整 Plugins，顶层新增项未继承，包内新增项阻断校验，历史读取失败可能误用空配置。
- 临时目录复现：连续构建 5 次，单份 8 MiB 资源在运行目录合计 40 MiB 逻辑大小。第二次构建保留 config，但未带入两处新增 JSON，迁移资源恢复为初始内容。
- 保持 Store 和运行文件写入隔离，不硬链接可写文件；沿用系统复制的写时复制能力，普通文件系统仍可用。
- 在现有清理预览中列出可精简历史，确认并持锁复核后只移除与 Store 完全一致的旧插件文件，保留清单并按原摘要重建回滚；保护活动目录和每个安装、档案的最近数据来源。
- 同一安装和档案内继承 Plugins 顶层新增数据、同模组目录新增数据、迁移资源及配置；停用或卸载时保留专属数据在扫描目录外，同身份重新启用可恢复。
- 拒绝接管同名冲突、链接和异常路径；不自动传播额外 DLL，不放宽包内原文件校验。修正未管理项预览、历史读取失败和未成功切换的构建污染后续数据来源。
- 清理额外检查旧档案与待恢复事务；单列历史文件逻辑大小，写时复制卷的实际释放量可能更低。历史精简中断时允许用原清单与 Store 重新构建，拒绝直接选用残缺目录。
- 验收：临时目录检查清理、回滚、改写隔离、切档、启停、冲突和失败恢复；不改真实用户部署。替代方案为仅优化支持写时复制的卷，普通卷仍会累积全量副本。

### 运行目录复用与历史加载器清理（已实现，0.2.0）

- 现状：除同档案纯启停外，每次切档都会新建运行目录并全量复制 `BepInEx/core`；历史精简只删 `plugins/` 和 `disabled/` 中的 Store 插件副本，历史目录中的 `BepInEx/core`、已删除档案的残留目录和未启用成功的 `unselected` 目录均长期累积。
- 改法：① 历史精简在写入 `compacted` 标记后一并清理历史目录中的 `game/BepInEx/core/`（逐文件校验摘要后移除并清理空子目录），并将已删除档案的残留目录与非活动 `unselected` 目录纳入存储清理预览，确认后逐文件核对摘要并自底向上移除；② 同档案重建（安装、更新、卸载、回滚等）在 Doorstop 提交成功后自动精简被取代的上一代目录中的可重建插件与 `BepInEx/core/` 副本（失败仅记日志并留待存储清理重试，不回滚已提交切换，不触碰其他档案或用户数据），同时修复 Nexus 下载在暂存后未清理 `Cache/Downloads/` 临时目录的泄漏；③ 切档时若目标档案存在最新未精简的完整运行目录，且条目、确认例外、Store、CUR 多目标载荷及游戏根 `BepInEx/core` 完全一致并通过完整性与依赖校验，则直接切换 Doorstop 复用该目录，仅在失配时重建。
- 影响：显著减少重复的 `BepInEx/core` 与插件副本占用，不改变现有档案格式、Doorstop 提交点或确认边界；`compacted` 目录继续保留 `generation.json`、`deployment.json`、配置与用户数据以供回滚重建。
- 替代：仅靠硬链接或 CoW 共享 `BepInEx/core` 仍会累积历史目录与孤立副本，且受文件系统限制；本方案先解决目录膨胀与清理闭环。

### Store 到运行目录的只读硬链接（已实现，0.2.0）

- 现状：此前为避免可写文件写穿 Store，所有模组部署一刀切走 `io::copy` 独占复制，导致 NTFS / ext4 上 Store 与每个运行目录重复占用空间且构建较慢。
- 改法：普通受管模组从 Store 发布到运行目录（`plugins/`、`disabled/` 补建、CUR `patchers/` 与 `sprites/`）时，除常见可写文本配置（`.cfg`/`.ini`/`.json`/`.toml`/`.xml`/`.txt`）继续独立复制外，其余不可变文件同卷优先 `fs::hard_link` 并设置只读保护，跨卷、达到链接上限或文件系统不支持硬链接时自动回退复制；`BepInEx/core`、`BepInEx/config`、`legacy:preserved-directory` 与运行期继承数据保持独立复制。删除 Store、暂存或清理运行目录时兼容清除只读属性。
- 影响：同卷下运行目录中的模组本体（DLL 与二进制资产）几乎零额外磁盘占用且显著加速构建；只读位拦截对硬链接文件的原地覆写，避免写穿 Store。
- 替代：全量硬链接但不设只读（原地改写会破坏 Store），或仅依赖系统 CoW（NTFS / ext4 不可用）。

## Windows 安装器迁移（已实现，待实机验收）

- 改动前：NSH 生成 Windows 载荷和 Inno Setup 脚本，项目包装脚本补入文档和清理规则，再用 ISCC 编译。
- 现状：保留 NSH Windows 载荷与 `just package-windows`，[windows-installer.nsi](../scripts/windows-installer.nsi) 与 `makensis` 生成无界面安装核心，[crates/installer](../crates/installer) 用 Win32/GDI 自绘 Cuprum 风格界面并内嵌核心、图标、字体子集与 `LICENSE` 原文，输出同名 `Cuprum-setup.exe`，保留 `Cuprum.zip`。安装器按用户安装到 `%LOCALAPPDATA%\Programs\Cuprum`，提供开始菜单快捷方式、可选桌面快捷方式和卸载入口；许可页显示 AGPL 原文。
- 卸载只清理应用自有文件及对应的注册项（卸载登记、AppUserModelId、通知激活 CLSID 与指向本安装的 Run 值），不动用户数据、模组或游戏目录。
- 检测到旧 Inno 安装的卸载登记（`com.naroxeno.cuprum_is1`）时提示先手动卸载，不静默运行旧卸载器，也不覆盖旧安装。
- 验收：已编译安装包，并在 Wine 临时前缀验证静默新装、NSIS 覆盖升级、卸载、文件与注册项清理及旧 Inno 安装提示；新 Win32 界面的交互与原生 Windows 临时环境验证待完成。不发布产物。

## 当前基线

| 功能 | 现状与代码入口 |
| --- | --- |
| 模组管理 | 支持 CUR、Nexus、本地文件与 Thunderstore。常规单包经暂存和 Store 校验后发布到 v2 运行目录。档案切换会复核已确认的操作。见[安装](core/install/overview.md)、[档案部署](core/profiles/overview.md)。 |
| Thunderstore | 联合安装及更新通过 v2 事务提交。默认隐藏已弃用包，已安装条目显示弃用警告。见[Thunderstore](core/thunderstore/overview.md)。 |
| CUR | 统一使用 CUR v3 声明式配方（官方 `cur-v3` 不可变分片、只读第三方源、本地 `.toml`/`.json` 配方），经 Resolvo、Store v2 与档案 v2 完成多目标域事务部署。见 [CUR](core/cur/overview.md)。 |
| 首次设置 | 设置向导和模组档案页的设置入口可创建并启用空档案，保留原档案、插件及加载器配置。见[档案部署](core/profiles/overview.md)。 |
| 联机 | EasyTier 2.6.4、C1 房间码、房主发现、客人回环转发和 Bridge 端口读数已接线。完整双机、实装插件与 QuickTest 的适用范围仍需验收。见[联机](core/multiplayer/overview.md)、[双机工单](bridge/w4-tickets/README.md)。 |
| 游戏与加载器 | Steam 启动、游戏目录识别与 BepInEx 本体准备和安装各有入口。见[启动](core/launch/overview.md)、[BepInEx 安装](core/install/overview.md#bepinex-本体)。 |
| 尚未接入 | 皮肤与备份页、内容库删除入口、配置覆盖部署仍待排期。 |

## 近期顺序

1. **接手与清理。** 功能索引已缩短，旧文档、无调用入口和占位页已清理，Hub 协调代码已按职责拆到私有子模块。用[验证指南](TEST-PLAN.md)核对后续改动。
2. **收尾代码质量。** 单包确认以执行计划派生预览和暂存路径。Nexus 详情从已加载快照读依赖，Bridge 轮询在 Hub 锁外等回包。档案镜像更新失败可记日志，激活标记决定切换结果。
3. **验证现有联机与部署。** 用正式版游戏跑双机 R1–R11，区分端口来源、对端发现、回环转发与游戏内加入结果。临时目录覆盖部署中断、账本写入失败、确认范围变化和备份恢复。
4. **先可靠恢复，再做复现。** 单包安装与档案切换的中断恢复明确后，再推进锁定清单、整合包和联机环境差异提示。

## 独立游戏运行目录实施计划（实施中）

1. **现有部署恢复和错误提示。** 已修复档案 JSON 先于激活标记落盘、首次接管尚未移动原目录、后续切换丢失入口三种恢复情形。任务中心显示具体恢复错误，重试失败写日志，成功后清理旧提示。Windows 临时目录覆盖上述中断和重复恢复。
2. **Windows 独立运行目录原型。** 已用临时目录组装游戏、BepInEx 核心和已验证的档案载荷。模块复用世代校验与 Store，实测 197 个文件、617.3 MiB，本机暖构建约 2.6 秒。用两个档案验证了插件与配置隔离。Windows 上用真实安装构建两代副本，验证配置哈希一致且修改新副本后旧副本未变。存档及插件内可写资源待验证，再评估文件复用。
3. **过平台启动门槛。** Windows 在 Steam 已运行时直接启动副本，已确认独立 EXE 路径、图形初始化、Steam 按正式 App ID 跟踪该进程以及 Bridge 握手。仍需验收经 Steam 启动独立副本、联机和版本更新，再到 Linux/Proton 做同项验收。[Proton 启动探针](core/launch/overview.md#linuxproton-独立运行目录验收)已通过模拟命令验证，待真实 Steam/Proton 环境。
4. **档案与启动记录 v2。** v2 存储与独立运行目录原型已实现。档案以稳定 ID 保存内容，按安装记录选择已发布的运行目录。已验证全新数据、改名后回滚及两个安装独立选择。v2 只发布档案的 BepInEx，切换写入 Steam 安装共用的 Doorstop 配置，Steam 库与应用按钮都走原安装的 App ID。桌面档案操作已接到 v2。Steam/Proton 实机验收单独进行。新版应用只读取新格式。
5. **Win/Linux 首次设置。** 设置向导确认后创建并启用新空档案，原有插件与配置保留在原路径。待 Windows 和 Linux/Proton 实装验收。
6. **迁移和退役。** 验收通过后，确认导入档案和资源的范围，恢复 Steam 原安装的正常目录结构。正式版收敛到独立运行目录一条写入路径。回归各来源安装、更新、启停卸载、切档、回滚和 Bridge 更新。旧文件的清理由单独的确认操作处理。

参考 [UCU 的游戏运行目录构建](https://github.com/ArchBlake/UCUModManager/blob/main/src/UcuModManager.Core/Virtualization/VirtualizedGameImageBuilder.cs)。

## 整合包（0.1.0 之后）

- 整合包采用独立清单，消费档案里的模组声明。包的可移植身份用来源、项目/版本标识与校验值表达，安装时再解析为本机 Store ID。先区分用户选择的顶层模组和解析所得的依赖锁定结果。
- 清单记录游戏与加载器版本约束。配置覆盖作为显式、可审核的包内容；本机安装路径、选用的运行副本、个人存档和机器配置留在本机。
- 应用整合包先解析来源、依赖、重复 GUID 和路径冲突，生成预览；确认后构建新档案和运行副本。失败保留当前安装的选择。0.1.0 不提供导入、导出或下载入口。

### 0.1.0 后：`.cupkg` 整合包（已批准，待实机验收）

[实现边界](core/profiles/cupkg.md)：手动项默认只引用，确认分发权后可用固实压缩容器内嵌；支持离线匹配、CUR 与 Thunderstore 在线补齐和本地 CUR 元包索引。

1. **先定清单。** 档案 v2 使用本机身份，不能直接分享。使用现有 `serde_json` 读写带格式版本的独立 JSON 清单，不增依赖；比 ZIP 少一道解包边界，代价是需维护清单兼容性。与 U11 的 `CUPK1:` 分享码分开，配置覆盖另审。
2. **从档案导出。** 根据 `automatic` 区分顶层选择与自动依赖，保留启停，记录游戏及 BepInEx 约束。全量锁定来源、项目、精确版本和载荷 SHA-256；缺身份或摘要须列明并阻止不完整导出。默认确认后只导出清单，不带本机部署信息。只有逐项授权的手动模组可内嵌。
3. **先跑通本地导入。** 从空目标开始，按锁定项匹配已验证的 Store 内容，不依赖 CUR 服务。列出缺项与冲突，不猜版本。确认后只补齐 CUR 与 Thunderstore 的缺失锁定版本；Nexus 和旧 GitHub 身份仅离线匹配。
4. **复用档案部署。** 检查环境、依赖、重复 GUID 和路径冲突，预览新档案。确认后持锁复核，计划变化须重新确认；用档案 v2 构建独立运行副本，验证通过才切换，不合并进当前档案。
5. **可选 CUR 元包。** 普通 CUR 发布要求插件归档，使用独立元包索引按版本引用同一份清单及其摘要，不改旧索引。元包本身不入 Store、不部署 DLL；复用本地导入流程，确认时复核撤销与摘要。
6. **验收。** 先验证安装和切档中断恢复；在 Windows、Linux 临时目录测试跨库往返、无 CUR、缺包、篡改、冲突、取消及过期预览，失败后原档案和启动选择不变。

## 待界面验收

- **模组浏览、CUR 与已安装（E、Y）。** 三个独立侧栏入口已接线。模组浏览默认 Thunderstore，可切换 Nexus。详情在宽窗并排显示，窄窗独立显示。Thunderstore 缓存目录可用时可查看版本与依赖，说明和更新日志按需读取。
- 核对搜索及平台位置保留、窄窗返回和焦点恢复、安装后状态同步、断网管理，以及 CUR 中原有清单条目的可达性。社区配方格式与发布流程继续单独评审。

## 前端维护性改造（已批准）

- 模组浏览作为新增页面样板：页面持有搜索、筛选及分页，两个来源共用分页与详情返回约定，保留各自操作。封面缓存区分失败与成功，刷新或重新进入结果可重试。
- 用具名任务状态取代跨页面读取的 busy 字符串；确认、取消、部署语义及 core 接口不变。
- 将启动按钮等已识别的 UI 同步长操作移到现有应用级 worker；不更换线程模型，不移除全局锁。
- 增加浏览返回的状态回归验证，实机验收另核对原生焦点和滚动。

## NSH 0.9.0 兼容升级（已批准）

- 同步升级 CLI、应用依赖和锁文件，迁移已移除的 Rust API；Linux／Windows 的直接构建显式保留封面 WebP 解码。
- 复核剪贴板、封面和 Thunderstore Markdown，运行桌面构建、测试及可用平台的打包检查。保持现有界面和 core 语义；新特性另行评估。若原生构建遇到阻塞，可暂留 0.8.1。

## Thunderstore 后续验收

- 验证真实包的同源更新、禁用项、共享 Store、反向依赖、跨源完整载荷匹配及版本未知；确认失败时原部署不被误覆盖。
- 独立身份目录与显式同路径单插件迁移已接入；仍需真实模组验收。未有可信缓存或显式映射的跨源识别、跨路径迁移、全源联合依赖更新及批量更新仍待后续评审。

## 第三轮基础（已批准）

- 不接入 Metadata-generator 的 Thunderstore JSON；读取已有 Nexus 元数据的插件 GUID、版本和摘要，仅作候选证据。
- 先实现[只读事务模型](core/transactions/overview.md)与精确依赖图；求解器选型、任务中心接线和实验性 Linux Generation 部署衔接已实施。

### 0.2.0 P1：档案切换提交点（已实现）

- Doorstop 切换后若清理历史标记失败，原流程仍返回部署错误，整合包会尝试删除已激活档案。
- 以 Doorstop 配置原子替换为提交点。提交前失败保持原选择，提交后清理失败保留新选择并记录日志，下次切走前重试。
- 复用现有标记与启动选择，不增加恢复日志文件，不回写旧配置。验收覆盖切换前失败、切换后清理失败与重试。

### 0.2.0 P2：cupkg 载荷类型（内部流程已实现）

- v1 清单仍要求插件 DLL，纯 JSON 翻译只走[内部载荷流程](core/profiles/cupkg.md#内部载荷)。旧迁移目录的可写资源规则也不适合直接复用。
- 在 core 内部用 `PackageKind` 区分 `Mod` 和 `Localization`。皮肤保留扩展空间，暂不接受该类型。
- 共享 Store、摘要、路径校验及冲突检查。DLL、GUID 与 BepInEx 依赖由模组校验，翻译仅接受本地 JSON，不部署到 Plugins。
- v1 继续按原格式读写模组。P2 只验证翻译载荷的暂存、校验和入库，等确认原生加载规则后再评审游戏写入和混合包格式。
- 沿用[超集设计原则](../AGENTS.md#架构与格式)，旧格式在边界转换，不为每一代建立平行模型。当前不引入第二套格式或部署流程。

### Cuprum UNI-HEALTH 1-bit 像素终端风 UI、任务流与联机重构（已实现，0.2.0）

- 现状：此前桌面界面保留 5 套主题（含浅色 Patina），侧栏存在折叠父节点与行间横线，模组档案页有通栏维护按钮与常驻创建区，单包安装需跨区去任务抽屉二次确认，任务中心无核心任务日志旁路，EasyTier 成员表缺少直连/中继与延迟遥测。
- 改法：① 主题收敛为 `Console`（纯黑 `#000000` + 中性钢灰硬框 + `#32E67F` 终端绿主强调 + 临床绿 `#3BE882` / 终端青 `#38D6F0` / 琥珀黄 `#F5C042` / 危急红 `#FF5555`）与护眼 `One Dark`，保留 `Theme.toml` 覆盖，历史 `"copper"`/`"patina"`/`"tokyonight"`/`"light"` 静默回退到 `Console`；② 控件去平滑动效（保留原生平滑滚动）、硬反色、外焦框、离散方块进度条、6 FPS 步进加载与 `16×16` 1-bit 像素图标，主页支持 NSH 原生 WGSL `Code rain` 动态背景（切页/失焦/`reduced-motion` 自动暂停，设置页可关）；③ 侧栏扁平分组 + 低频项沉底 + 底部启动坞与紧凑终端状态条；模组档案页单行工具栏 + `维护` 菜单 + 按需新建栏 + 行内 `···` 菜单；④ 扩展 `crates/core/src/easytier/status.rs` 解析通道类型与延迟，联机页按闲置/联机态互斥切换并把权限警示收束为顶部条件条（维持 R10 不自提权）；⑤ 在 `crates/core/src/logs.rs` 增加零依赖只读任务日志旁路（`thread_local!` 任务标签），任务中心支持取消/重试/脱敏诊断复制，无冲突白名单单包直达执行、批量勾选与高风险操作原地弹出 `pacman` 风格事务确认单。
- 影响：显著强化《未知伤亡》终端辨识度、降低日常操作摩擦与可访问性风险；零新增外部 crate 依赖；`crates/core` 仍完全独立于 UI，不突破既有破坏性确认与 R10 安全边界。
- 替代：引入 `tracing`/`tracing-subscriber` 改造日志链需增依赖并重写大量 `core` 日志调用，本轮不采用；跳过卸载/切档确认会破坏安全边界，改用原地 `Enter` 确认单兼顾效率与安全。

## 待审提案

### Core 安装与部署职责收敛（已批准）
- 单包现状：`Hub::apply_package` → `apply_generation_package` 持共享锁复核 → `packages::import_package` 写 Store → v2 发布。建议 `packages` 只负责载荷入库与复用校验；留在包模块的旧部署、备份与档案提交代码单独归类，先核对调用者，不直接删。
- 切档现状：`Hub::apply_confirmed_profile` → 持锁复算 `ApplyOp` → `publish_v2` 构建并校验快照 → 更新原档案条目、发布新副本并比较后切换启动选择。将发布与激活归部署协调模块、档案读写留给档案模块；共享锁从 Thunderstore 归回部署层，保留原锁、时机和恢复路径，不强并 v2 与旧世代后端。
- 整合包现状：`finish_cupkg_downloads` 在临时 Store 校验 → 持共享锁复核 → 写正式 Store、创建独立档案 → 同一 v2 发布入口构建并激活。保留成功后激活、失败不改当前选择；`cupkg` 管清单、匹配与导入计划，来源管网络取件，执行层复用入库与发布，不另造部署入口。
- `Hub` 保留调用入口和用例编排；`transactions` 保持纯求解、差异与校验，部署 I/O 不下沉进去。按单包 → 切档 → 整合包推进，先更新对应模块文档；不改公开接口、格式、安全边界、错误及确认行为，不新增依赖。
- 验收：一次性目录检查单包入库冲突、确认过期、切档和恢复、整合包成功激活及失败保留原选择；按批限制构建资源。备选是只重命名或移动文件，风险较低，但写入职责仍分散，不推荐。

### .cupkg 固实压缩与在线补齐（已批准）
- 普通 `.cupkg` 一律用现有 `flate2` 将整个 Stored ZIP 压入单一 Gzip 流，无内嵌时也封装清单。旧 ZIP 与裸 JSON 保留兼容读取；CUR 元包只发布纯 JSON 清单，不分发二进制。清单 schema 与本地 CUR 元包索引不变。
- 保留路径、文件数、大小与摘要校验；限长解压到独立临时文件后复用 ZIP 验证，不同时保留两份展开数据。Gzip 字典较小；备选 7z 固实需要启用现有 `sevenz-rust` 写入特性并新增容器验证，本轮不推荐。
- 在线补齐只处理 CUR、Thunderstore 的缺失锁定版本，不自动升级或引入新依赖；Nexus、手动项和旧 GitHub 身份不联网。移除旧 GitHub 模组清单及其安装和自动更新路径；CUR 的 GitHub Releases 载荷下载保留，不迁移已安装身份。
- 预览列出来源与 HTTPS 主机，确认后下载；沿用现有来源约束并逐跳检查，不接受包自带 URL、不用代理或携带凭据。CUR：raw.githubusercontent.com、github.com、release-assets.githubusercontent.com；Thunderstore：thunderstore.io、old.thunderstore.io、gcdn.thunderstore.io、cdn.thunderstore.io、ccdn.thunderstore.io。
- 下载、解包、摘要和部署预检在临时区完成；再持部署锁复核快照和依赖，复用 Profile v2 发布。缺包、撤销、冲突、取消或摘要不符不切换原档案。来源适配器各自成文件，OS 专属实现按平台拆文件。
- 验收含旧包兼容、固实往返与解压限额、精确下载、重定向白名单、取消和部署失败；构建前确认资源余量，不重跑全量测试。

- **CUR 预加载补丁。** 经档案 v2 部署包内 patchers 的写入与冲突规则待评审。默认配置合并及 `.pacnew` 延后。

- **统一错误上报与依赖冲突展示（已接线，待发行包验收）。** 覆盖 EasyTier 下载、档案设置和 Thunderstore 安装。任务卡与日志通过事件编号关联，冲突卡显示相关依赖要求。
  1. **上报。** 保留 `HubError` 的类型与原因链。在操作边界生成事件 ID、操作与阶段、本地化摘要、可用操作和可分享详情。用同一个 ID 关联页面、任务中心和日志，提示可直接打开对应卡片。
  2. **日志。** 先移除完整房间码，复制摘要只使用允许公开的字段。复用 NSH 的 `catch_error`、runner 日志和日志入口，验收发行包能查到事件 ID 后再决定是否合并现有会话日志。第一轮沿用现有依赖。
  3. **接线。** 先覆盖 EasyTier 下载、档案迁移和 Thunderstore 安装。区分业务阻塞、操作失败与用户取消。保留重试入口，同一次失败只保留一张任务卡。
  4. **冲突。** core 从 Resolvo 的冲突图提取包、版本、来源和相关依赖链。按证据展示版本冲突、缺失依赖与重复插件。解包后才确认的重复插件用载荷校验结果解释。求解器原文放在可展开的技术详情里。
  5. **文案。** 任务卡先说明无法安装哪个版本，再逐条列出相关模组各自需要的版本，末尾加「冲突点」。例如「同一档案只能启用一个核心库版本，无法同时满足这两个要求」。
  6. **下一步。** 缺失版本可刷新目录，版本冲突可试算兼容版本。试算成功后展示具体改动并沿用现有确认流程，确认前复核快照。停用、卸载或切换来源由用户明确选择。
  7. **验收。** 用临时档案覆盖直接与间接冲突、缺失候选、重复插件、取消和过期预览。核对三条流程的页面提示、任务卡、日志 ID 与脱敏摘要，并在 Windows、Linux 发行包检查日志入口。

- **联合求解器（已批准实验，Linux 执行已接入）。** 推荐先验证 Resolvo 0.12.2（BSD-3-Clause，Rust 1.85.1+），备选 PubGrub 0.4.0（MPL-2.0，Rust 1.92+），避免自行实现回溯求解。
  Resolvo 的 union requirements、constrains、locked/favored 候选更直接表达跨源提供、冲突、固定版本；PubGrub 同样可表达，但需要虚拟包及额外编码。两者为 Rust 库，不需 C++ 求解器；实际二进制增量及平台构建尚未测量。
  先用独立的内存适配器验证官方 Thunderstore 精确版本、已安装包强制保留、禁止降级及隐式换源、已验证本地提供者；求解输出转换为现有 TransactionPlan，不写磁盘。
  已安装包为硬需求，当前版本是偏好而不是锁；明确选定版本才锁定。未知来源证据不自动生成等价关系；不保证全局最少变更。
  已完成内存适配器和任务中心预览与实验性执行，锁文件增加 13 个包（含 Resolvo 本体），未更新已有包版本；release 体积和 Windows 尚未测量。
  验收覆盖联合升级、无解链、多个提供者、禁用包、重复 GUID、未知版本、取消与确定性；先测依赖树、release 体积及 Linux/Windows 构建，再决定正式接入。参考 [Resolvo](https://github.com/prefix-dev/resolvo)、[PubGrub](https://github.com/pubgrub-rs/pubgrub)。


- **档案切换恢复（Z3、Z8）。** 在写入 Plugins 前记录已确认操作与原状态，完成账本和活动档案提交后清理。恢复时核对记录、账本和磁盘，碰到确认范围变化或未知文件时保留现场供用户决定。
- **档案写入边界。** 将从当前部署建档、改名、删除和应用的约束放在 core 用例中，界面负责确认与展示。实施前明确入口与错误报告，覆盖档案激活标记和现有持久化数据。
- **Profile / Deploy 隔离（Z3、Z8，待平台验证）。** 当前切档逐项改写共用的 Plugins。Core 已加入[快照原型](core/profiles/generations.md)，保留共享 Store，按游戏安装区分激活状态，按稳定档案 ID 保留历史。
  先在一次性游戏副本验证固定的 `BepInEx/plugins` 入口。Linux/Proton 验证目录符号链接替换，Windows/NTFS 验证 Cuprum 自有 junction 更新目标。用项目已支持的 BepInEx 构建经 Steam 启动，核对 A → B → A 实际加载的插件及切换中断的结果。平台验证失败则保留原部署方式，带恢复记录的整目录交接作为备选另审。
  从 Store 用独立副本构建快照，记录精确包版本、部署路径和 SHA-256，核对重复路径、GUID 和文件完整性后发布。快照目录位于插件扫描树外，只有激活目标供游戏加载。旧快照重激活前复核；发现运行期写入造成漂移时停止并报告。
  游戏关闭且持有该安装的部署锁时，复核用户确认的输入并切换入口。实际入口指向为激活事实，`active.txt` 和 `Links.json` 不参与新模式的激活提交。失败时保留旧代，重启按入口对账，回滚只重选已验证的旧代。
  首次启用须确认迁移范围并保留可恢复的原 Plugins。散装插件仅经显式选取纳入档案，Bridge 作为显式插件记录随快照部署。首版隔离插件集合，BepInEx 本体、patchers、可写配置和存档由游戏安装共享。
  验收先验证两个档案互切、关闭 Cuprum 后经 Steam 启动、回滚和首次迁移恢复。普通安装、更新、启停、Thunderstore 多包及 Bridge 统一接入快照流程后再开放迁移。临时目录覆盖提交前后强退、磁盘不足、并发写入、异卷 Store、大小写冲突和旧档案升级。

- **联合事务接线进展。** 已接入 Linux 精确同源安装/升级、完整世代校验与激活、恢复记录、任务中心执行/恢复/快照还原，以及隔离模式的启停、卸载和切档。独立首次迁移可以导入散装文件、空目录及 Bridge，保留原目录并验证完整目录树。普通本地导入、Nexus PackagePlan 已接线；同路径显式跨源迁移及 Bridge 安装已接入，Bridge 通过 DLL 元数据协议常量与运行时握手检测兼容性。待继续支持需要追加依赖的联合跨源迁移、禁用散装文件的无损重新启用、可写插件资源与快照漂移处理、危险故障注入及实机验证。

## 正式版前准备

- **CUR v2 索引拆分（已批准）。** `cuprum.toml` 不变；独立版本记录与撤销记录，由 Store CI 发布小目录和按包的不可变快照。客户端只读取所需包，离线可浏览上次目录，联网确认前重算计划。不改 Profile、Store 或 Resolvo；独立入口保留旧索引。验收覆盖跨仓生成/解析、索引故障隔离、旧版迁移、撤销和确认前变更。见 [CUR v2](core/cur/overview.md#v2-静态快照)。

- **0.1.0 P0：CUR 版本范围。** 在保留精确 `@version` 的基础上，使用 pacman 风格比较符和逗号交集；保留 Resolvo、精确档案版本和不可变 Store，不采用 npm 式语法。Cuprum 和 Bridge 协议作为只读系统版本参与匹配。发布工具、PR 校验、共享测试、开发者文档及 Skill 一同迁移；先发布支持范围的客户端，再接受公开索引的范围声明。

- **发布门槛。** 当前不急于正式发布；优先验证安装、更新、档案切换、事务恢复、联机及跨平台体验，待主要功能稳定后再安排正式版。预发布不等于免除第三方服务注册或其他合规义务。
- **Nexus OAuth 与应用注册（调研完成，待审）。** 参考[UCU OAuth 调研](third-party/ucu-nexus-oauth.md)，现有 API Key 测试流程暂不改动。稳定测试构建就绪后按 Nexus 政策申请 Cuprum 自有应用身份，再评审 OAuth PKCE、回调、令牌刷新和跨平台凭据存储的库选型及安全边界。
  不复用其他应用身份，不放宽 Premium 权限或绕过下载入口；真实授权和 Linux / Windows 验收通过后再纳入正式版。当前不实施、不申请注册、不增加依赖。

## 远期方向

- **可复现环境。** 先做只含授权来源引用的锁定清单，记录精确版本、载荷摘要、加载器与角色要求。先手工交换和核对，再接入一键导入。
- **运行时诊断。** 从只读探测游戏版本、进程、Steam 兼容工具及渲染能力开始，再考虑可撤销配置和性能对照。
- **Dedicated 与性能研究。** 先验证现有 Dedicated 入口的启动、就绪与停止，记录可复现的单机与双机数据。低渲染、无头和独立 .NET 各自验收。
- **开放模组规范。** 以版本化清单、样例和离线验证为起点，等社区试用后再决定打包 CLI、模板和更多自动化。

- **pre.3 稳定化：** Linux 独立可写资源首版及默认 Store 手动清理已接入；待进一步验证可变插件内资源、跨平台行为、共享内容库及快照保留策略。正式发布前仍需实机测试。

### v0.1.0-pre.3 发布检查（草案）

- [x] 联合升级、同路径跨源迁移、可恢复部署快照及旧目录接管。
- [x] Linux 显式资源目录跨更新、切档、回滚保留；默认内容库清理确认和引用复核。
- [x] 使用真实模组目录的独立副本再次验证迁移及资源保留（新增 CustomSprites 文件后重新安装 Bridge，内容保留）。
- [ ] Linux/Proton 启动实际游戏，验证 Bridge、配置、资源和模组加载。
- [ ] Windows 本地 NTFS 游戏副本可确认试用世代部署。验收 Steam 加载、切档中断及恢复后再正式开放。
- [ ] 整理预发布说明，明确需要用户确认的迁移、清理及实验功能边界。

### 0.2.0 第三方游戏翻译与混合包（已批准，正式版限定）

- [#2](https://github.com/Cuprum-Unknown/Cuprum/issues/2) 的本地译本复用 [#1](https://github.com/Cuprum-Unknown/Cuprum/issues/1) 的单 JSON 载荷、Store 与验证，不管理官方文件、Demo、CCL 或 macOS。
- [Locale 调研与方案](core/hub/localization.md)表明文件名决定语言选择。每个译本独立命名，按安装共享，玩家在游戏内选用。
- Doorstop 不能提交外部 Lang 写入。部署协调器持共享锁，按安装 ID 保存归属，单文件事务独立恢复，并保护 Store 引用。
- v1 要求 DLL。仅带译本时使用 [v2 混合清单](core/profiles/cupkg.md#v2-混合清单)，复用现有容器，逐项授权内嵌，档案发布后另行确认安装。
- 替代方案是单独传 JSON，无法随包交付。随档案切换还需跨目标提交，本期不采用。

### 0.2.0 CUR 宿主兼容性与显式升级（已批准）

- Bridge 0.1.2 限制 Cuprum 低于 0.2.0，旧档案预检也会拦住修复它的升级。
- Bridge 0.1.3 保留 Cuprum 最低版本 0.1.0，以协议范围 `>=1.0.0,<2.0.0` 表达兼容性。旧发布记录不变。
- 仅在同源显式升级时允许被替换版本的宿主约束失配。保留原档案，使用现有求解、确认和部署复核完整目标。
- 不整体跳过预检，也不因宿主升级自动改写锁定依赖或替换模组。

### CUR v3 声明式配方与类 AUR 自由度（已实现，待实机复核）

- 现状：原 CUR v2 写死单一官方源、单条 GitHub Releases `.zip`、固定 `BepInEx/plugins/` + 必含 DLL 布局，无 `pkgrel`、跨源依赖与非插件载荷，上游不按 Cuprum 格式重打包就无法收录。
- 改法：已分四阶段实现零脚本、纯文件级声明式 CUR v3 配方（本地支持 `toml` 仅启用 `parse` 特性，远端索引继续 JSON）并统一收口官方源、第三方源与本地配方（移除旧 v2）：① Phase 1：统一 v3 Schema、`revision (pkgrel)`、多源命名空间（官方 `cur:<ns>/<name>`、第三方 `cur:<repo>/<ns>/<name>`、本地 `cur:local/<ns>/<name>`）、多 `sources`（`zip`/`7z`/`rar`/单文件 + `manual`）、分级主机信任（Tier 1 内置白名单 + Tier 2 外域高亮逐次确认 + 防 SSRF 与 Nexus CDN 拦截）、文件级声明式组装与本地配方直装；② Phase 2：跨源 `thunderstore:*` 依赖、`bepinex` 宿主虚拟版本、`optdepends`、范围与跨源 `conflicts` 及 `replaces`；③ Phase 3：`StoreEntry` `layout_version: 2` 多目标域载荷，Profile v2 运行目录部署 `patchers`、`config`（基线追踪 + `.cur-new` 防覆盖）、`sprites` 及复用 `Localizations.json` 的 `lang` 翻译事务；④ Phase 4：设置页第三方只读 CUR v3 源管理、独立缓存与命名空间防冒充校验、CUR 浏览页来源/类型/标签筛选。
- 影响：官方目录切换至不可变 `cur-v3` 分支（`cur/v3/catalog.json` + 提交锁定的按包分片），既有 `CuprumBridge` 已迁移为 v3 配方；`StoreEntry` 与 `Profile v2` 向后兼容既有数据、官方 ID 与档案。
- 替代：引入嵌入式打包脚本（Lua/Rhai/WASM）带来 RCE 与审阅成本，不采用；仅放宽单归档路径探测无法覆盖多源叠加与多载荷类型。详见 [CUR 模块文档](core/cur/overview.md#v3-声明式配方)。
