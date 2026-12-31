<p align="center">
  <img src="crates/app/assets/branding/cuprum-package.png" width="128" height="128" alt="Cuprum 像素铜矿图标">
</p>
<h1 align="center">Cuprum</h1>
<p align="center">
  <strong>为《<a href="https://store.steampowered.com/app/4576490/">未知伤亡</a>》打造的开源桌面助手</strong><br>
  配好模组，分享给队友，从 Steam 进游戏。
</p>

<p align="center">
  <a href="https://github.com/Cuprum-Unknown/Cuprum/releases/latest"><img alt="最新正式版" src="https://img.shields.io/github/v/release/Cuprum-Unknown/Cuprum?style=for-the-badge&amp;logo=github&amp;label=Release&amp;labelColor=242629&amp;color=bc633d"></a>
  <a href="https://www.nexusmods.com/scavprototype/mods/1653"><img alt="Cuprum on Nexus Mods" src="https://img.shields.io/badge/Nexus_Mods-Cuprum-b95822?style=for-the-badge&amp;logo=nexusmods&amp;logoColor=white&amp;labelColor=242629"></a>
  <a href="https://aur.archlinux.org/packages/cuprum-bin"><img alt="cuprum-bin on the AUR" src="https://img.shields.io/badge/AUR-cuprum--bin-1673a7?style=for-the-badge&amp;logo=archlinux&amp;logoColor=white&amp;labelColor=242629"></a>
</p>
<p align="center">
  <img alt="Alpha" src="https://img.shields.io/badge/status-alpha-bc633d?style=flat-square">
  <img alt="Windows and Linux" src="https://img.shields.io/badge/platform-Windows_%7C_Linux-287665?style=flat-square">
  <a href="https://github.com/Cuprum-Unknown/Cuprum/releases"><img alt="GitHub 发行包下载量" src="https://img.shields.io/github/downloads/Cuprum-Unknown/Cuprum/total?style=flat-square&amp;label=downloads&amp;color=35877b"></a>
  <a href="LICENSE"><img alt="AGPL-3.0-or-later" src="https://img.shields.io/badge/license-AGPL--3.0--or--later-795b84?style=flat-square"></a>
</p>
<p align="center">
  <a href="README.md">English</a> · <strong>简体中文</strong> &nbsp; │ &nbsp;
  <a href="https://www.nexusmods.com/scavprototype/mods/1653?tab=images">界面截图</a> ·
  <a href="https://github.com/Cuprum-Unknown/Cuprum-Docs">项目文档</a> ·
  <a href="https://github.com/Cuprum-Unknown/Cuprum-Store">社区仓库</a> ·
  <a href="https://github.com/Cuprum-Unknown/Cuprum/issues">问题反馈</a>
</p>

## 单人一套，联机一套，再留一套试新模组

昨晚和朋友联机用的是哪个版本？那个会冲突的模组关了吗？把这套配置存成一份**模组档案**，下次开黑前切回来就行。各档案拥有独立的运行目录，并通过只读硬链接共享同一份本地不可变内容库，切换时无需重复下载或冗余复制。

| | 你可以在 Cuprum 里做什么 |
| --- | --- |
| **🔎 找模组** | 在 Thunderstore 与只读 Nexus Mods 社区目录（点击直达浏览器 `?tab=files` 下载页）间切换搜索，也可以浏览 [Cuprum 用户仓库（CUR）](https://github.com/Cuprum-Unknown/Cuprum-Store)、第三方只读 CUR v3 仓库及本地 `.toml`/`.json` 配方。 |
| **📦 装模组** | 直接导入 ZIP、7z、RAR 或 DLL，或把多个 CUR / Thunderstore 模组加入批量队列一次确认安装。内置 Resolvo 依赖求解，提前标出缺失前置、版本冲突与外部下载域名。 |
| **🧰 管理环境** | 安装或修复 BepInEx 5 LTS / 实验性 6 Mono，同档案增量启停免全量重建，支持部署回滚与一键存储清理。 |
| **☁️ 分享与备份** | 导出 [`.cupkg` 整合包](docs/core/profiles/cupkg.md) 并在线补齐 CUR / Thunderstore 锁定版本，通过私密 GitHub Secret Gist 云端备份纯 JSON 档案清单，并在「游戏翻译」中并存对比多份正式版 JSON 译本。 |
| **🎮 和朋友联机** | 通过 EasyTier 建房并分享房间码，实时查看对端通道类型（`P2P`/`RELAY`）与延迟。联机功能仍在实验阶段，需另装兼容的联机模组。 |
| **🎨 换个风格** | 1-bit 像素终端风界面支持简体中文、英语和日语，内置 **Console**（默认）与 **One Dark** 两套暗色主题、本地 `Theme.toml` 自定义覆盖、1x/2x/3x 整数缩放与可开关的主页字符雨背景。 |

### v0.2.0 主要更新

> [!WARNING]
> 升级前请先备份存档和模组。

- **CUR v3 声明式配方与主从分栏工作区**：统一官方仓库、本地 `.toml`/`.json` 配方与第三方只读源，支持多文件/多归档来源、`pkgrel` 修订号、跨源 `thunderstore:*` 依赖、多目标域部署（`plugins`、`patchers`、`config` + `.cur-new`、`sprites`、`lang`）及分级主机信任（Tier 1 白名单 + Tier 2 域名显式确认与 DNS 固定）。
- **`.cupkg` 整合包与 GitHub Secret Gist 云备份**：导出固实压缩的 `.cupkg` 整合包（支持逐项授权内嵌本地模组与译本）；同时支持 GitHub Device Flow（仅 `gist` 权限）云端备份与恢复纯 JSON 档案清单，绝不上传模组二进制文件或本机路径。
- **更快的档案切换与更省空间的运行目录**：档案 v2 支持同档案增量启停、Store 到运行目录同卷只读硬链接、切档无变更直接复用完整运行目录、提交后自动精简上一代可重建副本以及一键清理已删除档案残留目录。
- **正式版社区游戏翻译**：无需安装 BepInEx，导入完整 JSON 译本、对照本机 EN 检查全结构覆盖率与占位符差异，同一语言可并存多个译本并在游戏内自由切换。
- **UNI-HEALTH 像素终端重设与无阻塞后台任务**：主题收束为 `Console` 与 `One Dark`，采用扁平分组侧栏与底部终端状态条；新增批量事务队列与原地 `pacman` 风格确认单、按任务隔离日志及基于 Hub 只读快照的无锁后台下载与扫描。
- **Nexus Mods 合规调整**：移除个人 Nexus API Key 直连下载，保留只读社区目录、普通浏览器 `?tab=files` 下载跳转与本地压缩包导入。

## 下载与安装

请前往 [最新正式版](https://github.com/Cuprum-Unknown/Cuprum/releases/latest) 下载 Windows 或 Linux 安装包。当前仍处于 Alpha 阶段。

| 平台 | 安装方式 |
| --- | --- |
| **Windows** | 运行 `Cuprum-setup.exe`（自绘 Win32 安装界面 + 按用户安装的 NSIS 核心），或完整解压 `Cuprum.zip` 后打开 `Cuprum.exe`。 |
| **Linux** | 运行 `curl -fsSL https://raw.githubusercontent.com/Cuprum-Unknown/Cuprum/main/install.sh \| sh` 即可安装到用户主目录（`~/.local`）。通过 `sh -s --` 传入 `--version <tag>` 可指定版本，`--from` 可安装本地下载的文件。也可以解压 `Cuprum.tar.gz`，保留可执行文件旁的 `nsh/` 目录，在解压目录内运行 `./Cuprum`。Cuprum 原生运行，需要 GTK 4.14+，游戏通过 Proton 运行。 |
| **Arch Linux** | 从 AUR 安装 [`cuprum-bin`](https://aur.archlinux.org/packages/cuprum-bin)，例如 `paru -S cuprum-bin`。 |

macOS 原生支持已列入计划。Cuprum 是独立桌面应用，**请勿将它放进游戏的 BepInEx 目录**。

> [!WARNING]
> 启用模组档案前，请备份重要存档和模组。Cuprum 接管后，请避免手动改动受管文件，也别让其他管理器同时管理这份游戏。卸载 Cuprum 或清理应用数据前，请先恢复原有模组环境，确认游戏可以正常加载。

### 第一次启动

1. 按初始化向导选择游戏目录、按需安装 BepInEx 并初始化首个模组档案。
2. 打开「模组浏览」或「CUR」挑选模组，或导入本地压缩包/配方。在确认单或「任务中心」核对变更清单后确认安装。
3. 在「模组档案」选好这次要玩的组合，通过 Steam 启动游戏。

<details>
<summary><strong>约朋友开一局</strong> · 房间码与可选的联机桥</summary>

所有玩家先装好 Casualties Together 等兼容的联机模组及其依赖，在「设置 → 多人游戏」配置 EasyTier 2.6.4。房主到「多人游戏」建房并分享 C1 房间码。队友用房间码加入后，把 Cuprum 显示的回环地址填入游戏的联机界面。

房主默认端口为 `7790`。加入者可留空房主端口，让 Cuprum 自动发现。需要在游戏内联动状态与控制联机时，可以通过 CUR 安装可选的 [CuprumBridge](https://github.com/Cuprum-Unknown/CuprumBridge)。

</details>

<details>
<summary><strong>从早期测试版迁移</strong> · 旧数据目录与联机桥</summary>

仅当旧数据目录需要更名为 `Cuprum` 时使用。先关闭游戏和 Cuprum，在源码目录执行 `python3 scripts/migrate-app-data.py "<旧数据目录>"`，Windows 上将 `python3` 换成 `py -3`。传入包含 `Settings.json` 的目录。[迁移脚本](scripts/migrate-app-data.py)会将其移到同级的 `Cuprum`，在旧位置保留目录链接。目标已存在时脚本会停止。

如果手动安装过旧版联机桥，先将旧桥目录移出 BepInEx 的插件目录，再通过 CUR 安装新版。此前启用过自动开房或加入的玩家需重新打开对应开关。等大家都升级后再建新房间。

</details>

## 构建与参与开发

Cuprum 使用 Rust 和 [NSH](https://nsh.dev) 开发。请准备稳定版 Rust、NSH CLI **0.12.0** 和 `just`。Linux 下还需要 Clang 和 GTK 4 开发文件。

```sh
git clone https://github.com/Cuprum-Unknown/Cuprum.git
cd Cuprum
just dev
```

<details>
<summary><strong>检查、打包与 Linux 桌面入口</strong></summary>

| 命令 | 用途 |
| --- | --- |
| `just check` / `just test` | 通过 NSH 检查工作区或运行测试。 |
| `just lint` | 运行 `cargo fmt --check` 与 `cargo clippy --workspace --all-targets -- -D warnings`。 |
| `just package-linux` | 在 `dist/linux/` 生成 Linux 程序目录和压缩包。 |
| `just package-appimage` | 输出到 `dist/appimage/`。将 `appimagetool` 加入 `PATH` 或设置 `NSH_APPIMAGETOOL`。运行仍需 GTK 4.14+。 |
| `just package-windows` | 在 `dist/windows/` 生成 ZIP 和 `Cuprum-setup.exe`。交叉编译与 NSIS 工具见 [justfile](justfile)。 |

使用 Linux 压缩包时，先安装 Python 3，再从源码目录运行 `bash scripts/register-linux-launcher.sh "<包含 Cuprum 的目录>"` 即可添加应用菜单入口。移动解压目录后请重新执行。AUR 包已包含桌面入口。也可以在源码目录运行 `sh install.sh --from dist/linux/Cuprum.tar.gz` 将构建好的包安装到 `~/.local`；`sh install.sh --uninstall` 只移除已安装的程序，不改应用数据。

</details>

遇到问题可以[提交 Issue](https://github.com/Cuprum-Unknown/Cuprum/issues)，附上操作系统、Cuprum 版本和复现步骤，记得隐去凭据与房间码。也欢迎参与翻译、提交代码或[发布社区包](https://github.com/Cuprum-Unknown/Cuprum-Store)。

**Cuprum 开发 QQ 群**　`1134512060`

[功能索引](docs/FEATURES.md) · [开发路线图](docs/ROADMAP.md) · [测试计划](docs/TEST-PLAN.md) · [第三方许可与署名](docs/third-party/)

## 无 Claude 开发政策

Cuprum 采取无 Claude 开发政策，以抗议 Anthropic 对开放人工智能研究施加的限制，以及技术权力日益集中的趋势。

本项目禁止在任何官方开发及贡献活动中直接或间接使用 Anthropic 的 Claude 系列模型。允许使用其他人工智能模型辅助开发。

我们强烈呼吁下游项目及独立 Fork 遵循相同原则。详见 [CONTRIBUTING.md](CONTRIBUTING.md)。

## 致谢

**Casualties Unknown Hub** 和 **UCU Mod Manager** 为模组管理功能提供了灵感。联机功能移植了[陶瓦联机](docs/third-party/terracotta.md)的部分代码。**Arch Linux** 的社区包分发模式启发了 CUR，**Nix** 则启发了将内容库与实际运行环境分开的设计。

感谢《未知伤亡》的开发者，BepInEx、EasyTier、NSH 和 Resolvo 的维护者，以及每一位帮忙测试、翻译、反馈和制作模组的社区成员。

Cuprum 是独立的非官方社区项目，与游戏开发者没有隶属或背书关系。第三方内容归各自创作者所有。Cuprum 不采集遥测数据，本机凭据（如可选的 GitHub OAuth 令牌）仅以 AES-256-GCM 加密保存在本机。

<details>
<summary>🎵 开发者碎碎念</summary>

本人是苦逼高三牲，平时大约有 0.00000001 个时间能真正拿来玩 CU，所以更新可能会慢一点。

（另外，舞萌 DX 真好玩。）

</details>
