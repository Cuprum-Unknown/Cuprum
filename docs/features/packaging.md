# 构建与打包

状态与其他领域见[功能索引](../FEATURES.md)。

### S. 打包发布

- **S1 (P0)** 单文件自包含可执行（Windows exe + Linux）；内嵌：依赖目录、不兼容目录、发布说明（`Version {version}.txt`）、离线公告副本。
- **S2 (P0)** `Data/` 目录（可执行文件旁）优先于内嵌资源，允许用户手改目录数据；改动按文件时间戳重载。
- **S3 (P0)** 版本号来自二进制自述（编译期注入），并与发布说明文件名对应；启动时读它决定公告频道（预发布 / 正式）。
  core、app、installer 三个 crate、Cargo.lock 和 nsh.json 使用同一版本。Windows 安装器显示完整版本（例如 `0.2.0-pre.3`），NSIS 数字版本字段取主、次、补丁号并补零（`0.2.0.0`）。
- **S4 (P1)** SemVer 解析与比较：`^v?\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$`；数值段按数值、数字段低于字母段、字母段忽略大小写比较；正式版高于同号预发布。
- **S5 (P1)** Linux 包：tar.gz（可执行文件、`nsh/`、图标、desktop entry、metainfo、`LICENSE`、README 与 `docs/` 发行文档）；`just package-linux` 在 NSH 产出后补入许可证与发行文档并重打包；桌面入口在含空格路径下也能启动。
  [install.sh](../../install.sh) 将 GitHub Release 的 `Cuprum.tar.gz` 安装到用户主目录：默认下载固定仓库的 release 并核对 `SHA256SUMS`（旧 release 缺少校验文件时警告跳过），校验归档路径与条目类型后解包。程序装到 `$PREFIX/lib/cuprum`（`PREFIX` 默认 `$HOME/.local`），`$PREFIX/bin/cuprum` 指向它，桌面入口、图标与 metainfo 写入 XDG 数据目录（默认 `$PREFIX/share`）并刷新桌面数据库。支持 `--version TAG`、`--from`（本地 tar.gz 或解包目录）、`--prefix` 和 `--uninstall`；拒绝覆盖非本安装的启动器文件，卸载只移除程序、启动器和桌面文件，保留应用数据。
  Arch Linux x86_64 的 [cuprum-bin](../../packaging/aur/cuprum-bin/PKGBUILD) 使用 GitHub Release 的 `Cuprum.tar.gz`，按 SHA-256 校验。将配方复制到临时目录运行 `makepkg`，核对 `makepkg --printsrcinfo` 与同目录的 `.SRCINFO` 一致。安装后可通过 `cuprum` 和桌面菜单启动，程序能读取相邻的 `nsh/` 资源。升级时用 `vercmp` 确认预发布版低于同号正式版。
- **S6 (P1)** Windows：单 exe；DPAPI 可用；注册表探 Steam。
  `just package-windows` 将现行功能索引、已归档的架构与交接文档及第三方署名加入 Windows 包并重打 ZIP；[windows-installer.nsi](../../scripts/windows-installer.nsi)（需要 `makensis` 或 `MAKENSIS`）生成无界面安装核心，[crates/installer](../../crates/installer) 用 Win32/GDI 自绘 Cuprum 风格的安装界面，内嵌核心、应用图标、字体子集和 `LICENSE` 原文，生成 `Cuprum-setup.exe`。界面跟随系统语言提供中、英、日文，支持窗口缩放与每显示器 DPI，选项页包含安装位置、浏览和桌面快捷方式，许可页直接显示仓库 `LICENSE` 全文，选项页有「AGPL」按钮进入许可页，并要求勾选同意协议后才能安装，静默 `/S` 透传给核心。架构与交接文档在包内保留 `docs/` 下的原文件名。安装核心按用户安装到 `%LOCALAPPDATA%\Programs\Cuprum`，创建开始菜单快捷方式、可选桌面快捷方式和卸载登记，并在各阶段写进度文件供界面显示；卸载只清理应用自有文件及对应注册项（卸载登记、AppUserModelId、CLSID 与指向本安装的 Run 值）。检测到旧 Inno 安装的卸载登记（`...\Uninstall\com.naroxeno.cuprum_is1`）时界面与核心都要求先手动卸载，不覆盖旧安装。
- **S7 (P2)** 发布流水线检查（GitHub Actions）：仅 main 能打 tag、版本可读、内嵌说明存在、tag 不重复、版本类型（预发布/正式）与 tag 一致、产物自报版本与 tag 一致。

- **S8 (P2, 暂不做)** 体积优化备选。实测现状（2026-11-17）：Linux 57.8 MB、Windows 56.7 MB、`Cuprum.zip` 23.0 MB、`Cuprum-setup.exe` 17.6 MB；打包 profile 已是 `opt-level=3` + thin LTO + `codegen-units=1` + `strip="debuginfo"`（见 justfile 顶部导出）。以下各项均未实施，按预估收益排序：

| 项 | 现状 | 做法 | 预估 | 代价 / 风险 | 决定 |
|---|---|---|---|---|---|
| nsh feature 裁剪 | 平台依赖开着 editor / emoji-picker / highlight / math / plot / rich-editor / term / shader 八项，而 `crates/app` 只 import `nsh_core::prelude` 与 `nsh_base::input` | 三个平台的 `features` 收成 `[]`（`nsh check` 已于 2026-11-17 临时验证通过并还原） | 57 → 约 35–40 MB | 需重跑 `just package-linux` 实测；生成的 `.nsh/rust/rust-*` 自带 `nsh-base` 的 `highlight`，未必能全砍 | 暂不做 |
| strip 符号表 | `strip = "debuginfo"`，保留符号 | 改 `strip = "symbols"` | -3~6 MB | 崩溃栈只剩地址，须另存 `.dbg` 才能回溯 | 暂不做 |
| 依赖降 opt | 全量 `opt-level = 3` | `[profile.release.package."*"] opt-level = "s"` | 约 -5% | 渲染与解码略慢，需先有渲染基准 | 暂不做 |
| panic = abort | 保持 `unwind`：nsh 靠它 catch 组件 panic 并显示错误界面 | 改 `abort` | -1~3 MB | 组件 panic 直接终止进程，nsh 错误界面失效 | 不做 |
| UPX 加壳 | 无 | 打包后加壳 | 约 20 MB | 杀软误报、启动解压开销，发行版尤其不合适 | 不做 |

> 量测注意：`just release` 只构建、不在 `.nsh/rust/target` 留产物（release 目录为空），精确 A/B 必须走 `just package-linux`（约 5 分钟）。
