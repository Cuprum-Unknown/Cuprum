<p align="center">
  <img src="crates/app/assets/branding/cuprum-package.png" width="128" height="128" alt="Cuprum pixel-art copper ore">
</p>
<h1 align="center">Cuprum</h1>
<p align="center">
  <strong>An open-source desktop companion for <a href="https://store.steampowered.com/app/4576490/">Casualties: Unknown</a></strong><br>
  Build a loadout, share it with friends, and launch the game through Steam.
</p>

<p align="center">
  <a href="https://github.com/Cuprum-Unknown/Cuprum/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/Cuprum-Unknown/Cuprum?style=for-the-badge&amp;logo=github&amp;label=Release&amp;labelColor=242629&amp;color=bc633d"></a>
  <a href="https://www.nexusmods.com/scavprototype/mods/1653"><img alt="Cuprum on Nexus Mods" src="https://img.shields.io/badge/Nexus_Mods-Cuprum-b95822?style=for-the-badge&amp;logo=nexusmods&amp;logoColor=white&amp;labelColor=242629"></a>
  <a href="https://aur.archlinux.org/packages/cuprum-bin"><img alt="cuprum-bin on the AUR" src="https://img.shields.io/badge/AUR-cuprum--bin-1673a7?style=for-the-badge&amp;logo=archlinux&amp;logoColor=white&amp;labelColor=242629"></a>
</p>
<p align="center">
  <img alt="Alpha" src="https://img.shields.io/badge/status-alpha-bc633d?style=flat-square">
  <img alt="Windows and Linux" src="https://img.shields.io/badge/platform-Windows_%7C_Linux-287665?style=flat-square">
  <a href="https://github.com/Cuprum-Unknown/Cuprum/releases"><img alt="GitHub release downloads" src="https://img.shields.io/github/downloads/Cuprum-Unknown/Cuprum/total?style=flat-square&amp;label=downloads&amp;color=35877b"></a>
  <a href="LICENSE"><img alt="AGPL-3.0-or-later" src="https://img.shields.io/badge/license-AGPL--3.0--or--later-795b84?style=flat-square"></a>
</p>
<p align="center">
  <strong>English</strong> · <a href="README.zh-CN.md">简体中文</a> &nbsp; │ &nbsp;
  <a href="https://www.nexusmods.com/scavprototype/mods/1653?tab=images">Screenshots</a> ·
  <a href="https://github.com/Cuprum-Unknown/Cuprum-Docs">Docs</a> ·
  <a href="https://github.com/Cuprum-Unknown/Cuprum-Store">Community packages</a> ·
  <a href="https://github.com/Cuprum-Unknown/Cuprum/issues">Issues</a>
</p>

## One game, several loadouts

Keep a solo profile, a co-op profile and a third one for testing new mods. Each profile tracks exact mod versions and enabled state in its own isolated runtime directory while sharing an immutable local Store via read-only hard links, so switching back reuses verified files without redownloading.

| | What you can do |
| --- | --- |
| **🔎 Browse** | Search Thunderstore and the read-only Nexus Mods community directory (with direct browser hand-off to `?tab=files`), or explore the [Cuprum User Repository (CUR)](https://github.com/Cuprum-Unknown/Cuprum-Store), read-only third-party CUR v3 repositories and local `.toml`/`.json` recipes. |
| **📦 Install** | Import ZIP, 7z, RAR or DLL files, or queue multiple CUR and Thunderstore mods into a batch transaction. Resolvo resolves dependencies, flags conflicts and highlights external download domains before confirmation. |
| **🧰 Maintain** | Install or repair BepInEx 5 LTS or experimental 6 Mono, toggle mods incrementally without rebuilding the whole runtime, roll back to earlier loadouts and reclaim unused storage. |
| **☁️ Share & Backup** | Export [`.cupkg` modpacks](docs/core/profiles/cupkg.md) with online CUR/Thunderstore completion, back up portable JSON profile manifests to your private GitHub Secret Gist and manage full-game JSON translations side by side. |
| **🎮 Play together** | Create an EasyTier room and share a room code with friends, with live peer channel (`P2P`/`RELAY`) and latency telemetry. Multiplayer is experimental and requires a compatible multiplayer mod. |
| **🎨 Customize** | Choose English, 简体中文 or 日本語 in a 1-bit pixel terminal UI with **Console** (default) and **One Dark** themes, optional local `Theme.toml` overrides, 1x/2x/3x integer scaling and a toggleable Code rain home backdrop. |

### Highlights in v0.2.0

> [!WARNING]
> Back up your saves and mods before upgrading.

- **CUR v3 declarative recipes & master-detail workspace**: Unified recipe model supporting multi-source archives/files, `pkgrel` revisions, cross-source `thunderstore:*` dependencies, multi-target deployment (`plugins`, `patchers`, `config` with `.cur-new`, `sprites`, `lang`), tiered host trust (Tier 1 allowlist + Tier 2 explicit confirmation & DNS pinning), local `.toml`/`.json` recipes and read-only third-party repositories.
- **`.cupkg` modpacks & GitHub Secret Gist cloud backup**: Export solid-compressed `.cupkg` modpacks (with optional authorized local embeds and translations), or sign in with GitHub Device Flow (`gist` scope only) to back up and restore portable JSON profile manifests without ever uploading mod binaries or local paths.
- **Faster profiles & leaner disk usage**: Profile v2 isolated runtimes with same-runtime incremental toggling, read-only hard links from Store to runtime, runtime directory reuse on profile switch, automatic compaction of superseded runtimes and storage cleanup for orphaned directories.
- **Community game translations**: Import full-game JSON translations without BepInEx, inspect full-structure coverage and placeholder diffs against local EN, and keep multiple translations for the same language side by side.
- **UNI-HEALTH pixel terminal redesign & non-blocking workers**: Converged `Console` and `One Dark` dark terminal themes, flat grouped sidebar with bottom terminal status strip, batch transaction queue with inline confirmation modal, per-task logs and lock-free background downloads/scans via read-only Hub snapshots.
- **Nexus Mods compliance**: Removed personal Nexus API key direct downloads in favor of the read-only community catalogue, standard browser links (`?tab=files`) and local archive import.

## Get Cuprum

Download the [latest release](https://github.com/Cuprum-Unknown/Cuprum/releases/latest) for Windows or Linux. Cuprum is currently in Alpha.

| Platform | Installation |
| --- | --- |
| **Windows** | Run `Cuprum-setup.exe` (Win32 setup UI with embedded per-user NSIS installer) or extract all of `Cuprum.zip` and open `Cuprum.exe`. |
| **Linux** | Run `curl -fsSL https://raw.githubusercontent.com/Cuprum-Unknown/Cuprum/main/install.sh \| sh` to install into your home directory (`~/.local`). Pass `--version <tag>` via `sh -s --` for a specific release, or `--from` for a local download. You can also extract `Cuprum.tar.gz`, keep `nsh/` beside the executable and run `./Cuprum` inside the extracted folder. Cuprum runs natively with GTK 4.14+; the game runs through Proton. |
| **Arch Linux** | Install [`cuprum-bin`](https://aur.archlinux.org/packages/cuprum-bin) from the AUR, e.g. `paru -S cuprum-bin`. |

Native macOS support is planned. Install Cuprum as a standalone app **outside the game's BepInEx folder**.

> [!WARNING]
> Back up your saves and mods before enabling profile management. Once Cuprum takes over, avoid editing managed files by hand or pointing a second mod manager at the same game. Before removing Cuprum or its data, restore your original mod setup and verify that the game loads it.

### Your first launch

1. Point the setup wizard at your game folder. Install BepInEx if your mods need it, and initialize your first profile.
2. Open **Browse Mods** or **CUR** (or import a local archive/recipe). Review changes in the confirmation modal or **Task Center** before confirming.
3. Select a profile under **Mod Profiles** and launch the game through Steam.

<details>
<summary><strong>Playing with friends</strong> · Room codes and the optional Bridge</summary>

Install a compatible multiplayer mod such as Casualties Together and its dependencies on each machine. Configure EasyTier 2.6.4 in **Settings → Multiplayer**. The host creates a room in **Multiplayer** and shares the C1 room code. Guests join with the code, then enter the loopback address Cuprum displays in the game's multiplayer menu.

The default host port is `7790`. Guests can leave the host port blank for automatic discovery. The optional [CuprumBridge](https://github.com/Cuprum-Unknown/CuprumBridge) adds in-game status and room controls and is available through CUR.

</details>

<details>
<summary><strong>Upgrading an early test build</strong> · Legacy data and Bridge</summary>

Only use this for an old data folder that needs renaming to `Cuprum`. Close the game and Cuprum first. From a source checkout, run `python3 scripts/migrate-app-data.py "<old data folder>"` (Windows: `py -3`). Pass the folder containing `Settings.json`. The [script](scripts/migrate-app-data.py) moves it to a sibling named `Cuprum` and leaves a directory link at the old path. It stops if the destination already exists.

If you installed the old Bridge manually, move its folder out of BepInEx plugins before installing the new Bridge from CUR. Re-enable automatic hosting or joining if you used it, and create a fresh room once everyone has upgraded.

</details>

## Build & contribute

Cuprum uses Rust and [NSH](https://nsh.dev). Install stable Rust, the NSH CLI **0.12.0** and `just`. On Linux, install Clang and the GTK 4 development files as well.

```sh
git clone https://github.com/Cuprum-Unknown/Cuprum.git
cd Cuprum
just dev
```

<details>
<summary><strong>Checks, packaging and Linux desktop integration</strong></summary>

| Command | Result |
| --- | --- |
| `just check` / `just test` | Check the workspace / run tests through NSH. |
| `just lint` | Run `cargo fmt --check` and `cargo clippy --workspace --all-targets -- -D warnings`. |
| `just package-linux` | Build the Linux directory and tarball in `dist/linux/`. |
| `just package-appimage` | Build in `dist/appimage/`. Put `appimagetool` on `PATH` or set `NSH_APPIMAGETOOL`. GTK 4.14+ is still required. |
| `just package-windows` | Build the Windows ZIP and `Cuprum-setup.exe` in `dist/windows/`. See the [build recipes](justfile) for cross-compilation and NSIS tooling. |

For the Linux tarball, run `bash scripts/register-linux-launcher.sh "<folder containing Cuprum>"` from the source checkout with Python 3 installed. Repeat after moving the folder. The AUR package already includes a desktop entry. Alternatively, `sh install.sh --from dist/linux/Cuprum.tar.gz` installs a built package into `~/.local`; `sh install.sh --uninstall` removes the installed program without touching app data.

</details>

Found a bug? [Open an issue](https://github.com/Cuprum-Unknown/Cuprum/issues) with your OS, Cuprum version and steps to reproduce it. Omit credentials and room codes. Translations, patches and [community packages](https://github.com/Cuprum-Unknown/Cuprum-Store) are welcome.

[Feature index](docs/FEATURES.md) · [Roadmap](docs/ROADMAP.md) · [Test plan](docs/TEST-PLAN.md) · [Third-party notices](docs/third-party/)

## Claude-Free Development

Cuprum adopts a Claude-Free Development Policy in protest against Anthropic’s restrictions on open AI research and the growing concentration of technological power.

Cuprum prohibits direct or indirect use of Anthropic’s Claude models in all official development and contribution activities. AI assistance from other models remains permitted.

We strongly encourage downstream projects and forks to adopt the same policy. See [CONTRIBUTING.md](CONTRIBUTING.md) for details.

## Credits

**Casualties Unknown Hub** and **UCU Mod Manager** inspired Cuprum's mod tools. Our multiplayer implementation includes code adapted from [Terracotta](docs/third-party/terracotta.md). **Arch Linux** inspired CUR's community packaging model. **Nix** inspired the separation between stored packages and active profiles.

Thanks to the developers of *Casualties: Unknown*, the maintainers of BepInEx, EasyTier, NSH and Resolvo, and everyone who tests builds, translates the app or shares mods.

Cuprum is an independent community project with no official affiliation or endorsement from the game developers. Third-party content belongs to its creators. Cuprum collects no telemetry and stores local credentials (such as the optional GitHub OAuth token) on your device with AES-256-GCM encryption.

<details>
<summary>🎵 A note from Naro-Xeno</summary>

I'm in my last year of high school, studying for the Gaokao. That leaves roughly 0.00000001 units of time to actually play CU, so updates may take a while.

Also, maimai DX is ridiculously fun.

</details>
