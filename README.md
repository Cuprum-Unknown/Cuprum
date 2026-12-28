<p align="center">
  <img src="crates/app/assets/branding/cuprum-package.png" width="128" height="128" alt="Cuprum pixel-art copper ore">
</p>
<h1 align="center">Cuprum</h1>
<p align="center">
  <strong>An open-source desktop companion for <a href="https://store.steampowered.com/app/4576490/">Casualties: Unknown</a></strong><br>
  Build a loadout, share it with friends, and launch the game through Steam.
</p>

<p align="center">
  <a href="https://github.com/Cuprum-Unknown/Cuprum/releases/latest"><img alt="Latest regular release" src="https://img.shields.io/github/v/release/Cuprum-Unknown/Cuprum?style=for-the-badge&amp;logo=github&amp;label=Release&amp;labelColor=242629&amp;color=bc633d"></a>
  <a href="https://github.com/Cuprum-Unknown/Cuprum/releases/tag/v0.2.0-pre.4"><img alt="Preview v0.2.0-pre.4" src="https://img.shields.io/badge/Preview-v0.2.0--pre.4-287665?style=for-the-badge&amp;labelColor=242629"></a>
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

Keep a solo profile, a co-op profile and a third one for that mod you just found. Each profile remembers which versions you picked and which mods are enabled. They share a local library, so you can switch back without downloading everything again.

| | What you can do |
| --- | --- |
| **🔎 Browse** | Search Thunderstore and Nexus Mods, or explore the [Cuprum User Repository (CUR)](https://github.com/Cuprum-Unknown/Cuprum-Store). Some Nexus features require an authorized account. |
| **📦 Install** | Import ZIP, 7z, RAR or DLL files. Review changes in the Task Center, including missing dependencies and conflicts. Cuprum resolves dependencies for supported packages. |
| **🧰 Maintain** | Install or repair BepInEx 5 LTS, try experimental 6 Mono, update mods and enable, disable or remove multiple mods together. |
| **🎮 Play together** | Create an EasyTier room and send a room code to your friends. Multiplayer is experimental and requires a compatible multiplayer mod. |
| **🎨 Customize** | Choose English, 简体中文 or 日本語 for the pixel-art UI. Switch between Copper, Patina, Console, One Dark and Tokyo Night. |

### New in [v0.2.0-pre.4](https://github.com/Cuprum-Unknown/Cuprum/releases/tag/v0.2.0-pre.4)

> [!WARNING]
> Back up your saves and mods before upgrading. Review the [release notes](https://github.com/Cuprum-Unknown/Cuprum/releases/tag/v0.2.0-pre.4) first.

**Redesigned CUR, Localization & About pages, plus smarter runtime reuse.** CUR now uses a responsive master-detail workspace with multi-column cards, compact list mode, three-tab package details (Description, Dependencies & Relations, Sources & Install), and unified multi-source caching. Profile switching now reuses intact runtime directories when unchanged, and storage cleanup compacts historical `BepInEx/core` copies and removes orphaned profile runtimes. Also fixes full-structure translation coverage checks, pins Tier 2 external DNS against rebinding, expands GH-Proxy asset types, upgrades to NSH 0.11, and removes the legacy downloads folder setting.

### Also in the 0.2.0 previews

**Share a modpack.** Export your co-op profile as a [`.cupkg`](docs/core/profiles/cupkg.md). Friends can preview the exact versions, approve missing CUR and Thunderstore downloads, and import everything into a new profile. Missing Nexus and manually installed files need to be supplied separately.

**Compare community translations.** Import a complete JSON translation, check coverage and placeholders, and keep multiple translations of the same language side by side. Pick one in the game. This works with the full game and needs no BepInEx.

## Get Cuprum

Choose the [regular release](https://github.com/Cuprum-Unknown/Cuprum/releases/latest) for everyday use or the [preview](https://github.com/Cuprum-Unknown/Cuprum/releases/tag/v0.2.0-pre.4) for CUR v3 recipes, modpacks and translations. Both are Alpha builds.

| Platform | Installation |
| --- | --- |
| **Windows** | Run `Cuprum-setup.exe` or extract all of `Cuprum.zip` and open `Cuprum.exe`. |
| **Linux** | Run `curl -fsSL https://raw.githubusercontent.com/Cuprum-Unknown/Cuprum/main/install.sh \| sh` to install into your home directory (`~/.local`). Pass `--version v0.2.0-pre.4` via `sh -s --` for a preview, or use `--from` for a local download. You can also extract `Cuprum.tar.gz`, keep `nsh/` beside the executable and run `./Cuprum` inside the extracted folder. Cuprum runs natively with GTK 4.14+. The game runs through Proton. |
| **Arch Linux** | Install [`cuprum-bin`](https://aur.archlinux.org/packages/cuprum-bin) from the AUR, e.g. `paru -S cuprum-bin`. Check the package version if you want to avoid previews. |

Native macOS support is planned. Install Cuprum as a standalone app **outside the game's BepInEx folder**.

> [!WARNING]
> Back up your saves and mods before enabling profile management. Once Cuprum takes over, avoid editing managed files by hand or pointing a second mod manager at the same game. Before removing Cuprum or its data, restore your original mod setup and verify that the game loads it.

### Your first launch

1. Point the setup wizard at your game folder. Install BepInEx if your mods need it.
2. Open **Browse Mods** or import a local file. Check the proposed changes in the **Task Center** before confirming.
3. Select a profile under **Mod Profiles** and launch the game through Steam.

<details>
<summary><strong>Playing with friends</strong> · Room codes and the optional Bridge</summary>

Install a compatible multiplayer mod such as Casualties Together and its dependencies on each machine. Configure EasyTier in **Settings → Multiplayer**. The host creates a room in **Multiplayer** and shares the code. Guests join with the code, then enter the address Cuprum displays in the game's multiplayer menu.

The default host port is `7790`. Guests can leave the host port blank for automatic discovery. The optional [CuprumBridge](https://github.com/Cuprum-Unknown/CuprumBridge) adds in-game controls and is available through CUR.

</details>

<details>
<summary><strong>Upgrading an early test build</strong> · Legacy data and Bridge</summary>

Only use this for an old data folder that needs renaming to `Cuprum`. Close the game and Cuprum first. From a source checkout, run `python3 scripts/migrate-app-data.py "<old data folder>"` (Windows: `py -3`). Pass the folder containing `Settings.json`. The [script](scripts/migrate-app-data.py) moves it to a sibling named `Cuprum` and leaves a directory link at the old path. It stops if the destination already exists.

If you installed the old Bridge manually, move its folder out of BepInEx plugins before installing the new Bridge. Re-enable automatic hosting or joining if you used it, and create a fresh room once everyone has upgraded.

</details>

## Build & contribute

Cuprum uses Rust and [NSH](https://nsh.dev). Install stable Rust, the NSH CLI **0.11.1** and `just`. On Linux, install Clang and the GTK 4 development files as well.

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
| `just package-linux` | Build the Linux directory and tarball in `dist/linux/`. |
| `just package-appimage` | Build in `dist/appimage/`. Put `appimagetool` on `PATH` or set `NSH_APPIMAGETOOL`. GTK 4.14+ is still required. |
| `just package-windows` | Build the Windows ZIP and installer in `dist/windows/`. See the [build recipes](justfile) for cross-compilation and installer tooling. |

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

Cuprum is an independent community project with no official affiliation or endorsement from the game developers. Third-party content belongs to its creators. Cuprum collects no telemetry and stores API credentials locally.

<details>
<summary>🎵 A note from Naro-Xeno</summary>

I'm in my last year of high school, studying for the Gaokao. That leaves roughly 0.00000001 units of time to actually play CU, so updates may take a while.

Also, maimai DX is ridiculously fun.

</details>
