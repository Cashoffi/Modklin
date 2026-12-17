# Modklin

**English** · [Русский](README.ru.md)

Modklin is a **Minecraft Java modpack editor for Prism Launcher on Windows x64**. Find missing dependencies, edit quests and change recipes in the pack you play. Local editing works without a GitHub account.

[App releases](https://github.com/Cashoffi/Modklin/releases) · [Modklin Dumper](https://github.com/Cashoffi/Modklin-dumper) · [Changelog](https://github.com/Cashoffi/Modklin/blob/main/CHANGELOG.md) · [Project map](https://github.com/Cashoffi/Modklin/blob/main/PROJECT_MAP.md) · [License](LICENSE.md)

Original author of Modklin — **Cashoffi** · [Original project](https://github.com/Cashoffi/Modklin) · [Release sources](https://github.com/Cashoffi/Modklin/releases)

## Open your first pack

1. Choose **Setup** or **Portable** under [Releases](https://github.com/Cashoffi/Modklin/releases). If there are no published builds yet, see [Building for Windows x64](#building-for-windows-x64).
2. Run the installer, or extract the Portable ZIP to a writable folder and run `Modklin.exe`. Keep `Modklin.portable` next to it. The portable edition stores settings and cached icons in `Data`.
3. In Modklin, select **Open Prism Launcher instance** and choose the instance folder. You can start checking mods, reading logs and editing configuration files or quests right away.

**Want to see the recipes Minecraft actually loaded?** Use [Modklin Dumper](#connect-modklin-dumper) to capture a snapshot from that instance.

## What you can do

| Task | Tools |
| --- | --- |
| Troubleshoot a pack | Find duplicate mods, missing dependencies and version conflicts. Inspect crash reports and KubeJS logs. |
| Edit recipes and tags | Browse the snapshot, inspect machine inputs and outputs, and edit eligible recipes by exact ID. |
| Build progression | Create FTB Quests chapters, connect advancements and write Patchouli entries. |
| Change gameplay | Set up loot rules, villager trades, starter items and world rules. |
| Tune the launch | Review Java and memory settings and compare FPS estimates. |
| Manage changes | Search configuration files, save revisions with Git and optionally sync with GitHub. |

## Connect Modklin Dumper

[Modklin Dumper](https://github.com/Cashoffi/Modklin-dumper) is the companion client mod. Its snapshot powers the in-game recipe and tag catalogs, item icons and comparisons of equivalent materials. The available data depends on your pack and its recipe viewer.

1. Choose the [Dumper release](https://github.com/Cashoffi/Modklin-dumper/releases) for your exact Minecraft version and loader. Put **one matching JAR** in the instance’s `mods` folder. On Fabric, install Fabric API too.
2. Open a single-player world in that instance. **Back up any snapshot you want to keep.** A full export replaces `.modklin/dump/` in the game folder.
3. Enter `/modklin dump` in chat. Stay in the world until the completion message appears.
4. Open the same instance in Modklin. Repeat the full export after changing mods, recipes or scripts. If only the resource pack changed, run `/modklin dump icons` to refresh the icons.

**No JAR for your version yet?** The guides below also explain how to build Dumper from source. You can keep using Modklin’s local tools without a snapshot.

If a machine category is missing, check the optional viewer listed in your version’s guide. For a partial export, see `capabilities` in `.modklin/dump/manifest.json`.

## Compatibility

The table lists the script generators built into Modklin. The **Dumper guide** column links to separate installation instructions for each version. A dash means no dedicated generator or guide. In-game compatibility has not been verified for every combination.

Install the scripting mod you select and any add-ons your rules require. The datapack-only profile disables script generation.

| Minecraft Java | Forge | Fabric | NeoForge | Dumper guide |
| --- | --- | --- | --- | --- |
| 1.12.2 | CraftTweaker | — | — | [Setup · 1.12.2](https://github.com/Cashoffi/Modklin-dumper/blob/1.12.2/README.md) |
| 1.16.5 | KubeJS, CraftTweaker | KubeJS | — | [Setup · 1.16.5](https://github.com/Cashoffi/Modklin-dumper/blob/1.16.5/README.md) |
| 1.18.2 | KubeJS, CraftTweaker | KubeJS, CraftTweaker | — | [Setup · 1.18.2](https://github.com/Cashoffi/Modklin-dumper/blob/1.18.2/README.md) |
| 1.19.2 | KubeJS, CraftTweaker | KubeJS, CraftTweaker | — | [Setup · 1.19.2](https://github.com/Cashoffi/Modklin-dumper/blob/1.19.2/README.md) |
| 1.20.1 | KubeJS, CraftTweaker | KubeJS, CraftTweaker | — | [Setup · 1.20.1](https://github.com/Cashoffi/Modklin-dumper/blob/1.20.1/README.md) |
| 1.21.1 | — | CraftTweaker | KubeJS, CraftTweaker | [Setup · 1.21.1](https://github.com/Cashoffi/Modklin-dumper/blob/1.21.1/README.md) |
| 26.1.2 | — | — | KubeJS | — |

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
