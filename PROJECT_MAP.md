# Modklin repository map

**English** · [Русский](PROJECT_MAP.ru.md) · [README](README.md)

Start with [`src/main.rs`](src/main.rs) for application state, navigation and background tasks. The folders group files by feature. Rust module names follow the declarations in `main.rs`. The [recipe editor](src/recipes/recipe_view.rs) declares several tool views, and the [quest editor](src/quests/ftb_quests_view.rs) declares the quest canvas, forms and artwork.

For a new screen, look up the feature below. Files ending in `_view.rs` usually contain the interface. Shared labels live in [locale.rs](src/ui/locale.rs).

## Repository root

- [`Cargo.toml`](Cargo.toml) — Package metadata and dependencies
- [`Cargo.lock`](Cargo.lock) — Exact dependency versions
- [`build.rs`](build.rs) — Windows executable resources and version information
- [`assets/`](assets/) — Fonts, icons, manifest and third-party credits
- [`tests/bridge_112.json`](tests/bridge_112.json) — Bridge fixture for Rust tests
- [`packaging/package.ps1`](packaging/package.ps1) — Build Setup and Portable packages
- [`packaging/release-notes.ps1`](packaging/release-notes.ps1) — Read the Cargo version’s entries from [CHANGELOG.md](CHANGELOG.md) and [CHANGELOG.ru.md](CHANGELOG.ru.md) for GitHub Releases
- [`.github/ISSUE_TEMPLATE/`](.github/ISSUE_TEMPLATE/) — Bilingual forms for bugs, suggestions, translations and questions
- [`packaging/Modklin.iss`](packaging/Modklin.iss) — Inno Setup installer definition
- [`.github/workflows/release.yml`](.github/workflows/release.yml) — Manual GitHub release workflow

## Folders in `src`

[`app`](#app) · [`ui`](#ui) · [`git`](#git) · [`project`](#project) · [`mods`](#mods) · [`diagnostics`](#diagnostics) · [`config`](#config) · [`bridge`](#bridge) · [`resources`](#resources) · [`recipes`](#recipes) · [`scripts`](#scripts) · [`loot`](#loot) · [`world`](#world) · [`quests`](#quests) · [`progression`](#progression)

## app

Application

| File | Responsibility |
| --- | --- |
| [`settings.rs`](src/app/settings.rs) | Preferences, settings tabs and account tasks |
| [`updater.rs`](src/app/updater.rs) | GitHub release checks, SHA-256 verification and Windows executable replacement |
| [`dumper.rs`](src/app/dumper.rs) | Dumper metadata, dump status, JAR validation and atomic installation |
| [`dumper_releases.rs`](src/app/dumper_releases.rs) | Public Dumper releases, exact asset selection and download |
| [`dumper_view.rs`](src/app/dumper_view.rs) | Dumper manager, background tasks and release cache |
| [`home.rs`](src/app/home.rs) | Project selection, recent projects and sorting |
| [`workspace.rs`](src/app/workspace.rs) | File table, filters and selection |
| [`bulk.rs`](src/app/bulk.rs) | Bulk action toolbar |

## ui

Shared interface

| File | Responsibility |
| --- | --- |
| [`design.rs`](src/ui/design.rs) | egui styles, shared widgets and vector icons |
| [`mc_theme.rs`](src/ui/mc_theme.rs) | Deepslate palette, fonts, textures, slots and tooltips |
| [`locale.rs`](src/ui/locale.rs) | English and Russian interface strings |

## git

Git and GitHub

| File | Responsibility |
| --- | --- |
| [`github.rs`](src/git/github.rs) | Device authentication, profiles, repositories and invitations |
| [`project_git.rs`](src/git/project_git.rs) | Project status, commits, synchronization and rollback |
| [`git_view.rs`](src/git/git_view.rs) | Branches, history and collaboration screen |

## project

Projects and Prism

| File | Responsibility |
| --- | --- |
| [`project.rs`](src/project/project.rs) | Modpack model, folders, archives and Modrinth index |
| [`prism.rs`](src/project/prism.rs) | Instance paths, components and Prism mod index |
| [`folder_snapshot.rs`](src/project/folder_snapshot.rs) | File snapshots for change detection |
| [`project_profile.rs`](src/project/project_profile.rs) | Profile detection and .modklin/project.json storage |
| [`mc_version_profile.rs`](src/project/mc_version_profile.rs) | Minecraft versions, loaders, scripting dialects and capabilities |

## mods

Mod metadata

| File | Responsibility |
| --- | --- |
| [`jar.rs`](src/mods/jar.rs) | Shared JAR metadata, dependencies and read limits |
| [`fabric.rs`](src/mods/fabric.rs) | Fabric metadata and nested JARs |
| [`neoforge.rs`](src/mods/neoforge.rs) | Forge and NeoForge metadata and JarJar dependencies |
| [`versions.rs`](src/mods/versions.rs) | Version comparisons and dependency constraints |
| [`maven.rs`](src/mods/maven.rs) | Maven versions and ranges |

## diagnostics

Diagnostics and launch

| File | Responsibility |
| --- | --- |
| [`diagnostics.rs`](src/diagnostics/diagnostics.rs) | Compatibility, dependency, duplicate and conflict checks |
| [`report.rs`](src/diagnostics/report.rs) | Diagnostics screen and suggested actions |
| [`crash_analyzer.rs`](src/diagnostics/crash_analyzer.rs) | Log parsing, error classification and Markdown summaries |
| [`crash_view.rs`](src/diagnostics/crash_view.rs) | Crash analysis screen and action confirmation |
| [`launch_tuner.rs`](src/diagnostics/launch_tuner.rs) | Hardware detection, Java, memory, FPS estimates and Prism settings |
| [`launch_view.rs`](src/diagnostics/launch_view.rs) | Launch tuning screen and configuration preview |

## config

Configuration

| File | Responsibility |
| --- | --- |
| [`config_files.rs`](src/config/config_files.rs) | Discover, search, read and save configuration files |
| [`config_text.rs`](src/config/config_text.rs) | Text editing, search and syntax highlighting |
| [`config_editor.rs`](src/config/config_editor.rs) | Document tabs, tool catalog and navigation |

## bridge

Bridge imports

| File | Responsibility |
| --- | --- |
| [`bridge_v1.rs`](src/bridge/bridge_v1.rs) | Manifest v1 validation, limits and JSON/NDJSON import |
| [`dump_registries.rs`](src/bridge/dump_registries.rs) | Optional Bridge v2 registries |
| [`recipe_dump.rs`](src/bridge/recipe_dump.rs) | Recipe snapshots, categories, slots and tags |

## resources

Resources and items

| File | Responsibility |
| --- | --- |
| [`registry.rs`](src/resources/registry.rs) | Resource ID index for folders and archives |
| [`registry_view.rs`](src/resources/registry_view.rs) | Registry search and browsing |
| [`item_names.rs`](src/resources/item_names.rs) | Localized item names and search |
| [`item_picker.rs`](src/resources/item_picker.rs) | Shared item picker |
| [`item_sort.rs`](src/resources/item_sort.rs) | EMI item sort order |
| [`recipe_assets.rs`](src/resources/recipe_assets.rs) | Asset sources for recipes, stations and icons |
| [`mc_icon_cache.rs`](src/resources/mc_icon_cache.rs) | Icon caching and invalidation |
| [`mc_model_renderer.rs`](src/resources/mc_model_renderer.rs) | Minecraft model rendering for icons |

## recipes

Recipes

| File | Responsibility |
| --- | --- |
| [`recipe_ir.rs`](src/recipes/recipe_ir.rs) | Normalized ingredients, outputs and recipe parameters |
| [`recipes.rs`](src/recipes/recipes.rs) | Drafts, machine templates and validation |
| [`recipe_patch.rs`](src/recipes/recipe_patch.rs) | Slot matching and patches to original JSON |
| [`recipe_export.rs`](src/recipes/recipe_export.rs) | KubeJS and CraftTweaker export |
| [`recipe_view.rs`](src/recipes/recipe_view.rs) | Recipe builder, slots and stage restrictions |
| [`recipe_browser.rs`](src/recipes/recipe_browser.rs) | Catalog, status filters and template selection |
| [`station_layouts.rs`](src/recipes/station_layouts.rs) | Station layout loading, slot roles and decorations |
| [`station_layouts.json`](src/recipes/station_layouts.json) | Station layout definitions |

## scripts

Scripts and translations

| File | Responsibility |
| --- | --- |
| [`crafttweaker_gen.rs`](src/scripts/crafttweaker_gen.rs) | ZenScript references, OreDict, tags and JEI APIs |
| [`pack_lang.rs`](src/scripts/pack_lang.rs) | Modpack translations and language file synchronization |
| [`tags.rs`](src/scripts/tags.rs) | Tag catalog, patches and export |
| [`tag_view.rs`](src/scripts/tag_view.rs) | Tag editor and script preview |
| [`unifier.rs`](src/scripts/unifier.rs) | Material matching, mod priorities and unification rules |
| [`unifier_view.rs`](src/scripts/unifier_view.rs) | Material scan and script preview |
| [`startup_content.rs`](src/scripts/startup_content.rs) | Startup item and block definitions, edits and export |
| [`startup_content_view.rs`](src/scripts/startup_content_view.rs) | Content forms, PNG previews and script previews |
| [`viewer_tooltips.rs`](src/scripts/viewer_tooltips.rs) | EMI and JEI visibility, information pages and tooltips |
| [`viewer_tooltips_view.rs`](src/scripts/viewer_tooltips_view.rs) | Viewer rules and formatted text editor |
| [`tooltips.rs`](src/scripts/tooltips.rs) | Legacy tooltip migration and path checks |
| [`astages.rs`](src/scripts/astages.rs) | AStages restrictions, storage and KubeJS generation |
| [`astages_view.rs`](src/scripts/astages_view.rs) | Stage editor and recipe restrictions |

## loot

Loot

| File | Responsibility |
| --- | --- |
| [`loot_tables.rs`](src/loot/loot_tables.rs) | Loot table discovery and datapack destinations |
| [`loot_rules.rs`](src/loot/loot_rules.rs) | Loot rules and patch storage |
| [`loot_export.rs`](src/loot/loot_export.rs) | LootJS and CraftTweaker generators |
| [`loot_rules_view.rs`](src/loot/loot_rules_view.rs) | Loot rule editor and output preview |

## world

World and gameplay

| File | Responsibility |
| --- | --- |
| [`world_rules.rs`](src/world/world_rules.rs) | Game rules, difficulty and datapack functions |
| [`world_rules_view.rs`](src/world/world_rules_view.rs) | Game rule editor |
| [`worldgen_rules.rs`](src/world/worldgen_rules.rs) | Spawn rules, feature inspection and generator detection |
| [`worldgen_export.rs`](src/world/worldgen_export.rs) | Forge and NeoForge datapack planning and synchronization |
| [`worldgen_rules_view.rs`](src/world/worldgen_rules_view.rs) | Mob and ore spawn editor |
| [`starter_kit.rs`](src/world/starter_kit.rs) | Starter items and datapack files |
| [`starter_kit_view.rs`](src/world/starter_kit_view.rs) | Starter kit editor |
| [`trades.rs`](src/world/trades.rs) | Villager professions, levels and offers |
| [`trade_view.rs`](src/world/trade_view.rs) | Trade editor |

## quests

FTB Quests

| File | Responsibility |
| --- | --- |
| [`snbt.rs`](src/quests/snbt.rs) | Typed SNBT parsing, serialization and hexadecimal IDs |
| [`ftb_quests.rs`](src/quests/ftb_quests.rs) | Quest tree, translations, migration and export |
| [`ftb_quests_view.rs`](src/quests/ftb_quests_view.rs) | Chapter navigation, background loading and item selection |
| [`ftb_quests_ui_assets.rs`](src/quests/ftb_quests_ui_assets.rs) | Themes, GUI icons and PNG lookup |
| [`quest_canvas.rs`](src/quests/quest_canvas.rs) | Quest canvas, links and dragging |
| [`quest_forms.rs`](src/quests/quest_forms.rs) | Chapter, quest, task and reward forms |

## progression

Advancements and books

| File | Responsibility |
| --- | --- |
| [`advancements.rs`](src/progression/advancements.rs) | Advancement discovery, criteria, layout and localized titles and descriptions for KubeJS or the modklin_advancements resource pack |
| [`advancements_view.rs`](src/progression/advancements_view.rs) | Advancement tabs, node editing and layout |
| [`patchouli.rs`](src/progression/patchouli.rs) | Patchouli books, categories, entries and pages |
| [`patchouli_view.rs`](src/progression/patchouli_view.rs) | Patchouli book editor |
