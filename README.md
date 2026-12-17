# Modklin

A local Minecraft Java modpack editor for Prism Launcher on Windows.

**English** · [Русский](README.ru.md) · [Releases](https://github.com/Cashoffi/Modklin/releases) · [License](LICENSE.md) · [Project map](https://github.com/Cashoffi/Modklin/blob/main/PROJECT_MAP.md) · [Changelog](https://github.com/Cashoffi/Modklin/blob/main/CHANGELOG.md)

- **Original author of Modklin** — Cashoffi
- **Original project** — https://github.com/Cashoffi/Modklin
- **Release sources** — https://github.com/Cashoffi/Modklin/releases

Each release page links to the source code for that exact version.

## Getting started

- **Setup** — Run the installer and start Modklin.
- **Portable** — Extract the ZIP to a writable folder and run `Modklin.exe`.
  Keep `Modklin.portable` next to the executable. Settings and cached icons
  are stored in the `Data` folder.

## What you can do

Open a Prism Launcher instance to inspect its mods, find missing dependencies and edit the pack. Local editing works without a GitHub account.

| Task | Tools |
| --- | --- |
| Troubleshoot a pack | Check duplicate mods and version conflicts, read crash reports and KubeJS logs. |
| Tune the launch | Review Java and memory settings and compare FPS estimates. |
| Edit progression | Build FTB Quests chapters, connect advancements and write Patchouli entries. |
| Change gameplay | Edit loot rules, villager trades, starter items and world rules. |
| Manage files | Search configuration files, compare changes and save revisions with Git. |

## When you need Modklin Dumper

**For the full set of tools, use [Modklin Dumper](https://github.com/Cashoffi/Modklin-dumper) with the same instance you edit.** The mod captures data from Minecraft after the pack loads. Modklin reads that snapshot from `<gameDir>/.modklin/dump/`, where `<gameDir>` is the instance’s game folder.

- **Without a snapshot** you can inspect mod files, analyze logs, edit configuration files and work on quests.
- **With a snapshot** you can browse recipes and tags loaded by the game, compare equivalent materials and edit eligible recipes by their exact IDs. Available entries depend on what the mod exported.

Refresh the snapshot after changing mods or scripts. If the Dumper repository is private, its link will only work for people with access. Dumper compatibility has not been verified for every Minecraft and loader combination.

## Script export profiles

The table shows which generators the editor can select. It does not certify in-game compatibility or Dumper support. Install the matching scripting mod and any add-ons your rules require. A dash means no dedicated script generator for that combination. The datapack-only profile disables script generation.

| Minecraft Java | Forge | Fabric | NeoForge |
| --- | --- | --- | --- |
| 1.12.2 | CraftTweaker | — | — |
| 1.16.5 | KubeJS, CraftTweaker | KubeJS | — |
| 1.18.2, 1.19.2, 1.20.1 | KubeJS, CraftTweaker | KubeJS, CraftTweaker | — |
| 1.21.1 | — | CraftTweaker | KubeJS, CraftTweaker |
| 26.1.2 | — | — | KubeJS |

## Feedback

[Search existing issues](https://github.com/Cashoffi/Modklin/issues) or [open a report or suggestion](https://github.com/Cashoffi/Modklin/issues/new/choose). Remove personal paths, account details and tokens from logs before sharing them.

## Distribution terms

You may use, modify and distribute Modklin free of charge. Selling Modklin
or its derivatives is prohibited. When distributing a version, credit
Cashoffi as the original author, link to the original project and provide
a direct link to the complete source code of your version, publicly
available free of charge. You may keep personal changes private.
See [LICENSE](LICENSE.md) for the full terms. Third-party licenses remain in effect.

## Building for Windows x64

Install stable Rust for `x86_64-pc-windows-msvc`, Visual Studio Build Tools
with C++ support and the Windows SDK. Run these commands in PowerShell 7
from the project root. Cargo downloads the versions listed in `Cargo.lock`.

```powershell
cargo test --locked -- --test-threads=1
cargo build --locked --release
./packaging/package.ps1
```

The executable is written to `target/release/modklin.exe`. The installer
and Portable ZIP are in a versioned folder under `target/dist`. The packaging
script downloads the Inno Setup compiler and verifies its signature.
