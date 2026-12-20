# Modklin changelog

**English** · [Русский](CHANGELOG.ru.md) · [Releases](https://github.com/Cashoffi/Modklin/releases)

<!-- Add each version under its own "## x.y.z" heading in both languages before running the release workflow. -->

## 0.1.3

- Fixed an issue in Launch and FPS where Prism Launcher could ignore memory settings, JVM arguments or the Java path. Modklin now writes missing settings to the correct section of `instance.cfg` and verifies the saved file.
- If your changes did not appear in Prism Launcher, quit it completely, including the system tray, reapply the settings in Modklin and reopen Prism Launcher.

## 0.1.2

- Find recipe stations by mod with `@mod`. Large Bridge dumps load in batches, and catalog searches run in the background.
- Edit custom crafting grids, assembly steps, output weights, processing time, energy, fluids, chemicals and enchantments. The editor preserves the original recipe type and shows unresolved output tags.
- Recipe cards now use more JEI layouts and show stored resources, alternative inputs and component variants. Improved icons for TaCZ and previews for Occultism rituals.
- Build FTB Quests chains from recipes and preview ingredients before choosing a route.
- Create AvaritiaNeo singularities with suggested names and colors. Review advancement changes and organize villager trades by level.
- For the latest recipe and item data on Minecraft 1.21.1, update Modklin Dumper to 0.1.2 and run `/modklin dump` again.

## 0.1.1

- Install, update or remove Modklin Dumper from the project sidebar. Modklin matches the Minecraft version and loader, then checks the SHA-256 checksum and JAR metadata before installation.
- Check dump status, copy export commands and see when Fabric API is missing.
- Edit advancement titles and descriptions in multiple languages. With KubeJS, translations are loaded from its assets. Otherwise, enable the `modklin_advancements` resource pack in Minecraft.

## 0.1.0

- Inspect Prism Launcher instances, check mod dependencies and diagnose crashes from local logs.
- Edit configuration files, FTB Quests chapters, advancements, loot rules and villager trades.
- Browse recipes and tags from a Modklin Dumper snapshot and compare equivalent materials. Dumper compatibility varies by game version and loader.
- Generate KubeJS or CraftTweaker scripts for supported project profiles.
- Save project revisions with Git and optionally sync with GitHub.
