# install

## 职责

负责解包到 staging、归档布局与归属规则、BepInEx 本体的检测与安装计划。普通模组由 `packages` 入 Store 并按档案部署。`install/layout.rs` 持有普通包载荷和 `UpgradePlan` 共用的归档布局规则，`install/plan.rs` 处理目标和归属冲突。

BepInEx 本体使用专用的 `plan_install` 生成计划，经 `Hub::apply_install` 执行。Bridge 用 `plan_payload` 生成计划并调用 `apply_upgrade`。

## 输入与输出

- `stage_archive(archive, staging_root)`：压缩包路径与一个尚不存在的 staging 目录；返回 `StagedArchive { staging_root, files }`。
- `stage_dll(dll, staging_root)`：release 只发裸 DLL 时使用；校验 `.dll` 扩展与 PE 头（`MZ`）后复制成只有一个文件的 `StagedArchive`。
- `plan_payload(staged, PlanTarget)`：可安装文件只有一个 DLL 时按裸 DLL 规则规划（名字优先；该模组只有一个已装 DLL 时，release 改名也替换它），否则交给 `plan_upgrade`。
- `plan_upgrade(staged, PlanTarget)`：根据归档布局、目标根与当前模组的归属范围生成 `UpgradePlan`；计划里同时列出冲突与警告。
- `normalize_install_name(name)`：把清单显示名变成可用作目录名的字符串。
- `detect(game_root)`：读 BepInEx 本体的安装状态（是否安装、是否完整、5 或 6、是否 IL2CPP）。
- `plan_install(game_root, staged, Mode)`：按白名单为本体生成计划；Fresh 把既有目标全部记为冲突，Repair 只替换白名单内的普通文件。
- `ensure_plugins(game_root)`：安装完成后确保 `BepInEx/plugins` 存在。
- `apply_upgrade(plan, backup_root)`：只有 `can_apply()` 为真才执行；返回备份目录、替换列表与新增列表。

## 游戏进程

- Linux 先看 `/proc/<pid>/exe` 是否落在游戏根内；Proton/Wine 的 exe 是 `wine64-preloader`，这时再看 `/proc/<pid>/cwd` 是否在游戏根内，且 `/proc/<pid>/cmdline` 第一个参数的文件名以 `.exe` 结尾并存在于该工作目录；命中即视为游戏运行。Windows 用隐藏窗口的 `tasklist` 查进程名，避免状态轮询反复闪出控制台；macOS 用 `pgrep`。

## 布局

- 归档含 `BepInEx/plugins/...` 时走 BepInEx 布局，只安装 `plugins/` 之后的部分；BepInEx 本体、`core`、`config` 等路径不写。
- 归档只含 DLL/资源、或含 `plugins/...` 时走 Mod 布局；`plugins/` 前缀映射到游戏的 Plugins 根，其余映射到当前模组目录。
- 裸 DLL 不套布局：优先按文件名（不区分大小写）匹配当前模组已装 DLL；找不到但该模组只有一个已装 DLL 时，直接替换它（覆盖 release 把空格改成点这类改名），并在计划里给出 warning。有多个已装 DLL 时仍要求名字唯一匹配，同名多个或找不到都直接失败，不会新建第二个 DLL。
- 去掉所有文件共有的单层 wrapper；`README.txt`、`.DS_Store`、`Thumbs.db`、`desktop.ini`、`__MACOSX` 忽略。

## 归属

已存在的目标文件只有在当前模组的 `source_path`（目录或文件）或 `dll_paths` 内才允许替换。其他已存在文件一律记为 conflict，计划不可执行。新增文件允许，但父链必须是目录或尚不存在；父链遇到 symlink 或普通文件时拒绝。

## 限制

- 最多 4096 个条目、单文件 512 MB、解包总量 2 GB。裸 DLL 与归档单文件同受 512 MB 上限，没有前两字节 `MZ` 即失败。
- 归档条目必须是 UTF-8 相对路径；拒绝绝对路径、盘符、`..`、冒号、尾点/尾空格、Windows 保留名、symlink 条目。
- 重复路径按小写比较拒绝，避免大小写不敏感文件系统上的覆盖。

## BepInEx 本体

`bepinex.rs` 负责 BepInEx 本体的检测与安装计划。它和模组安装共用 `UpgradePlan` 与 `apply_upgrade`，但归属规则不同：本体没有所属模组，也没有 `source_path`，白名单就是它的归属规则，普通模组的归属判断在这里不适用。

检测看游戏根：`BepInEx/` 目录、`core/BepInEx.dll`（5）或 `core/BepInEx.Core.dll`（6）、`winhttp.dll` 与 `doorstop_config.ini` 齐备才算完整，有目录但缺文件记为不完整；`major` 与 `version` 从 core DLL 的装配版本读。IL2CPP 用游戏根的 `GameAssembly.dll` 判断——该文件只出现在 IL2CPP 构建里，且放在根目录检查，避免把 6 的安装误判成 IL2CPP。

两条发行版，各自 pin 死版本、文件名、URL 与 sha256，不查询更新：

- BepInEx 5 LTS：5.4.23.6，`BepInEx_win_x64_5.4.23.6.zip`，来自 GitHub Releases；资产根就是 `BepInEx/` 与根目录的 doorstop、说明文件。
- BepInEx 6（Mono，experimental）：6.0.0-be.793，`BepInEx-Unity.Mono-win-x64-6.0.0-be.793+dbc82f0.zip`，来自 BepInEx 的 builds 站。资产布局与 5 同形（`BepInEx/` 加根目录的 doorstop 与说明文件），靠 `core/BepInEx.Core.dll` 与 5 区分。同为 Mono x64，不适用于 IL2CPP 游戏；nightly 通道会重建版本，所以 pin 到具体 build，禁止跟随“最新”。

白名单：`BepInEx/` 下除 `config`、`plugins`、`patchers` 及其子树之外的文件，加上游戏根的 `.doorstop_version`、`doorstop_config.ini`、`changelog.txt`、`winhttp.dll`。三棵子树是用户数据；doorstop 与注入器必须与可执行文件同级；上游压缩包里可能带示例插件或其它工具，白名单把它们挡在游戏目录外，只在计划里报 warning。下载大小与解包限制沿用压缩包的通用约束，sha256 在解包前校验。

两种模式：Fresh 用于未安装，目标已存在一律 conflict；Repair 只替换白名单内的既有普通文件，symlink 与目录仍 conflict，`config`/`plugins` 永远保留。安装完成后确保 `BepInEx/plugins` 存在。备份落在 `<AppData>/Backups`，与模组安装共用一条备份链，界面不承诺备份在游戏目录内。

## 失败模式

- `ArchiveError`：不支持的格式、路径越界、条目过大、加密/多卷/重定向条目、staging 写入失败、裸 DLL 缺 PE 头。
- `PlanError`：没有可安装文件、路径越界、重复路径、首次安装的目标已存在、裸 DLL 不是单文件/不叫 DLL/匹配不到或有多个同名已装 DLL。只有一个已装 DLL 时名字不匹配不算失败，走替换并给 warning。
- `ApplyError`：冲突未解决、目标在排队期间变化、备份或替换失败、回滚失败。回滚失败会同时带上原始错误与问题列表。备份路径必须解析在目标根内，越界时报 `Outside`，不会把绝对路径当备份名。
- 本体安装：`PlanError::Unsupported` 表示游戏是 IL2CPP；sha256 不符或下载失败在解包前终止；白名单过滤后没有文件则 `NoPayload`。

## 接线

本地模组页的手选文件入口调用 `Hub::prepare_local_import`。它按同样的规则准备 ZIP、7z、RAR 或裸 DLL，并通过任务中心预览和确认。文件名去扩展后按现有规则规范化为模组 ID，版本沿用载荷检测与回退规则。原文件由用户保管，准备失败或取消时只清理 staging。

GitHub 自动下载和 Nexus 自动安装使用 `<AppData>/Cache/Downloads/<stamp>-<pid>`，保留资产文件名。Nexus 页面的手动下载使用设置中的下载目录。Hub 把已下载资产解包或复制到 `<AppData>/Staging/<nanos>-<pid>`。`install::plan_package` 提取可部署载荷，Hub 据此生成 `PackagePlan`。属于其他已装模组的同 GUID DLL 会从计划剔除，并在预览里列为警告。取消或准备失败时清理 staging。

任务中心展示确认范围。用户确认后，`Hub::apply_package` 入库、复核已确认目标、部署到 Plugins 并保存账本，最后提交档案。 [普通包部署](../packages/overview.md#流程) · [各入口的提交顺序](../profiles/overview.md#部署与提交)

Local Mods 更新入口由 app 选择来源，远程模组页的 GitHub 行沿用该行的仓库与资产。GitHub 资产优先精确匹配清单 `asset`，精确名缺失时只接受唯一同形的可安装资产。清单未指定资产时取 release 里第一个 ZIP、7z、RAR 或裸 DLL。裸 DLL 先经 `stage_dll`，再进入对应的包计划。

`apply_install` 先查游戏进程。BepInEx 确认执行若遇到 `GameRunning`，本次执行结束并提示游戏仍在运行，保留计划供再次确认。`apply_upgrade` 在写入前备份全部替换目标，逐文件提交，失败时按逆序尝试回滚，并报告回滚失败。备份保留在配置的备份目录。

BepInEx 本体由 `Hub::prepare_bepinex` 下载并校验固定发行版的 SHA-256，解包后按本体白名单生成专用计划。确认后经 `apply_install` 执行，再由 `finish_bepinex` 确保 `BepInEx/plugins` 存在。取消时清理 staging。

GitHub 首次安装由 `Hub::prepare_remote_install` 检查游戏进程并确保 Plugins 目录存在。依赖预检通过后才下载和暂存，包内声明的依赖在生成计划时复查。准备时可以创建缺失的目录，载荷要等确认后才写入 Plugins。 [Hub 接口](../hub/overview.md#调用边界)

不做：一键升级、后台自动安装、release 页链接、把归档送进收件箱再确认。Update 在 `OutOfDate`、或生效源为 GitHub 且 release 版本高于已装版本时出现；禁用模组与无法确定来源的行不给，Nexus Standard 的 403 仍按失败展示。
