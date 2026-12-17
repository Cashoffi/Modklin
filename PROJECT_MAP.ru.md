# Карта репозитория Modklin

[English](PROJECT_MAP.md) · **Русский** · [README](README.ru.md)

Начните с [`src/main.rs`](src/main.rs). Здесь находятся состояние приложения, маршруты и фоновые задачи. Папки объединяют файлы по назначению. Имена модулей Rust заданы в `main.rs`. Часть экранов подключается в [редакторе рецептов](src/recipes/recipe_view.rs), а холст, формы и графика квестов — в [редакторе квестов](src/quests/ftb_quests_view.rs).

Чтобы найти экран, выберите нужный раздел ниже. Интерфейс обычно находится в файлах с окончанием `_view.rs`. Общие подписи лежат в [locale.rs](src/ui/locale.rs).

## Корень репозитория

- [`Cargo.toml`](Cargo.toml) — Параметры пакета и зависимости
- [`Cargo.lock`](Cargo.lock) — Точные версии зависимостей
- [`build.rs`](build.rs) — Ресурсы и версия Windows EXE
- [`assets/`](assets/) — Шрифты, иконки, манифест и сведения об авторах ресурсов
- [`tests/bridge_112.json`](tests/bridge_112.json) — Данные Bridge для тестов Rust
- [`packaging/package.ps1`](packaging/package.ps1) — Сборка Setup и Portable
- [`packaging/release-notes.ps1`](packaging/release-notes.ps1) — Подготовка описания выпуска по версии из Cargo.toml и записям в [CHANGELOG.md](CHANGELOG.md) и [CHANGELOG.ru.md](CHANGELOG.ru.md)
- [`.github/ISSUE_TEMPLATE/`](.github/ISSUE_TEMPLATE/) — Двуязычные формы для ошибок, предложений, правок перевода и вопросов
- [`packaging/Modklin.iss`](packaging/Modklin.iss) — Сценарий установщика Inno Setup
- [`.github/workflows/release.yml`](.github/workflows/release.yml) — Ручная публикация релиза на GitHub

## Папки в `src`

[`app`](#app) · [`ui`](#ui) · [`git`](#git) · [`project`](#project) · [`mods`](#mods) · [`diagnostics`](#diagnostics) · [`config`](#config) · [`bridge`](#bridge) · [`resources`](#resources) · [`recipes`](#recipes) · [`scripts`](#scripts) · [`loot`](#loot) · [`world`](#world) · [`quests`](#quests) · [`progression`](#progression)

## app

Приложение

| Файл | Назначение |
| --- | --- |
| [`settings.rs`](src/app/settings.rs) | настройки приложения, вкладки, параметры Git и фоновые задачи аккаунта. |
| [`updater.rs`](src/app/updater.rs) | стабильные GitHub Releases, проверка SHA-256 и замена Windows EXE с резервной копией. |
| [`dumper.rs`](src/app/dumper.rs) | метаданные Dumper, состояние дампа, проверка JAR и атомарная установка. |
| [`dumper_releases.rs`](src/app/dumper_releases.rs) | публичные выпуски Dumper, подбор и загрузка. |
| [`dumper_view.rs`](src/app/dumper_view.rs) | управление Dumper, фоновые задачи и кэш выпусков. |
| [`home.rs`](src/app/home.rs) | выбор сборки, недавние проекты и сортировка. |
| [`workspace.rs`](src/app/workspace.rs) | таблица файлов, фильтры, сортировка и выделение. |
| [`bulk.rs`](src/app/bulk.rs) | плавающая панель массовых действий. |

## ui

Общий интерфейс

| Файл | Назначение |
| --- | --- |
| [`design.rs`](src/ui/design.rs) | тема egui, общие компоненты и векторные иконки. |
| [`mc_theme.rs`](src/ui/mc_theme.rs) | палитра Deepslate, шрифты Tiny5 и Onest, текстура, фаски, кнопки, слоты и подсказки. |
| [`locale.rs`](src/ui/locale.rs) | языки и строки RU/EN. |

## git

Git и GitHub

| Файл | Назначение |
| --- | --- |
| [`github.rs`](src/git/github.rs) | OAuth Device Flow, профиль, репозитории и приглашения GitHub, системное хранилище токена. |
| [`project_git.rs`](src/git/project_git.rs) | Git проекта, .gitignore, статус, коммиты, синхронизация и откат. |
| [`git_view.rs`](src/git/git_view.rs) | экран Git проекта, выбор ветки, история, приглашения и фоновые задачи. |

## project

Проекты и Prism

| Файл | Назначение |
| --- | --- |
| [`project.rs`](src/project/project.rs) | модель сборки, открытие папок и архивов, индекс Modrinth. |
| [`prism.rs`](src/project/prism.rs) | поиск игрового каталога экземпляра, чтение компонентов и индекса модов Prism. |
| [`folder_snapshot.rs`](src/project/folder_snapshot.rs) | снимок путей, размеров и времени изменения для автообновления. |
| [`project_profile.rs`](src/project/project_profile.rs) | автоопределение профиля папок и архивов, чтение и сохранение `.modklin/project.json`. |
| [`mc_version_profile.rs`](src/project/mc_version_profile.rs) | матрица версий, загрузчиков, диалектов и возможностей профиля. |

## mods

Метаданные модов

| Файл | Назначение |
| --- | --- |
| [`jar.rs`](src/mods/jar.rs) | общие метаданные модов, стороны, зависимости и лимиты чтения JAR. |
| [`fabric.rs`](src/mods/fabric.rs) | метаданные Fabric, требования и вложенные JAR. |
| [`neoforge.rs`](src/mods/neoforge.rs) | метаданные Forge/NeoForge, зависимости и вложения JarJar. |
| [`versions.rs`](src/mods/versions.rs) | сравнение версий и проверка условий зависимостей. |
| [`maven.rs`](src/mods/maven.rs) | разбор версий и диапазонов Maven. |

## diagnostics

Диагностика и запуск

| Файл | Назначение |
| --- | --- |
| [`diagnostics.rs`](src/diagnostics/diagnostics.rs) | проверки совместимости, зависимостей, дубликатов и конфликтов. |
| [`report.rs`](src/diagnostics/report.rs) | экран диагностики и команды по найденным проблемам. |
| [`crash_analyzer.rs`](src/diagnostics/crash_analyzer.rs) | поиск и ограниченное чтение логов, классификация ошибок, сопоставление JAR и сводка Markdown. |
| [`crash_view.rs`](src/diagnostics/crash_view.rs) | подвкладка «Краши и логи», фоновый анализ, просмотр и подтверждение действий. |
| [`launch_tuner.rs`](src/diagnostics/launch_tuner.rs) | оборудование, аудит модов, четыре сценария FPS, память, Java и запись instance.cfg. |
| [`launch_view.rs`](src/diagnostics/launch_view.rs) | подвкладка «Запуск и FPS», оборудование текущего ПК, выбор JVM, предпросмотр Prism и прогноз FPS. |

## config

Конфигурация

| Файл | Назначение |
| --- | --- |
| [`config_files.rs`](src/config/config_files.rs) | обход, поиск, чтение и запись конфигов. |
| [`config_text.rs`](src/config/config_text.rs) | текстовый редактор, поиск и подсветка синтаксиса. |
| [`config_editor.rs`](src/config/config_editor.rs) | браузер конфигов, открытые документы и каталог «Инструменты». Общая верхняя панель и полноэкранные маршруты правил мира, стартового набора, торговли, Patchouli и достижений. |

## bridge

Импорт Bridge

| Файл | Назначение |
| --- | --- |
| [`bridge_v1.rs`](src/bridge/bridge_v1.rs) | контракт `manifest.json` v1, проверка путей и лимитов, чтение JSON/NDJSON и адаптация к каталогу рецептов. |
| [`dump_registries.rs`](src/bridge/dump_registries.rs) | чтение необязательных реестров Bridge v2. |
| [`recipe_dump.rs`](src/bridge/recipe_dump.rs) | чтение снимка Bridge, категорий, рецептов, слотов и тегов. |

## resources

Ресурсы и предметы

| Файл | Назначение |
| --- | --- |
| [`registry.rs`](src/resources/registry.rs) | локальный индекс ID ресурсов из файлов и архивов. |
| [`registry_view.rs`](src/resources/registry_view.rs) | просмотр и поиск по реестру. |
| [`item_names.rs`](src/resources/item_names.rs) | чтение переводов ресурсов и поиск по названиям. |
| [`item_picker.rs`](src/resources/item_picker.rs) | общий виджет поиска и выбора предметов. |
| [`item_sort.rs`](src/resources/item_sort.rs) | ключи сортировки предметов в порядке EMI. |
| [`recipe_assets.rs`](src/resources/recipe_assets.rs) | источники ресурсов, станций, рецептов и иконок. |
| [`mc_icon_cache.rs`](src/resources/mc_icon_cache.rs) | кэш иконок и отслеживание изменений ресурсов. |
| [`mc_model_renderer.rs`](src/resources/mc_model_renderer.rs) | отрисовка моделей Minecraft для иконок. |

## recipes

Рецепты

| Файл | Назначение |
| --- | --- |
| [`recipe_ir.rs`](src/recipes/recipe_ir.rs) | нормализация ингредиентов, выходов и параметров рецепта. |
| [`recipes.rs`](src/recipes/recipes.rs) | черновики, шаблоны машин и валидация рецептов. |
| [`recipe_patch.rs`](src/recipes/recipe_patch.rs) | RecipePatchset, сопоставление слотов и патч исходного JSON. |
| [`recipe_export.rs`](src/recipes/recipe_export.rs) | выбор экспортёра и генерация KubeJS/CraftTweaker. |
| [`recipe_view.rs`](src/recipes/recipe_view.rs) | интерфейс конструктора, карточки, слоты и «Закрыть стадией» для точного ID Recipe Manager. |
| [`recipe_browser.rs`](src/recipes/recipe_browser.rs) | каталог рецептов, фильтры статусов и выбор шаблона. |
| [`station_layouts.rs`](src/recipes/station_layouts.rs) | чтение раскладок, роли слотов и декорации. |
| [`station_layouts.json`](src/recipes/station_layouts.json) | данные раскладок рабочих станций. |

## scripts

Скрипты и переводы

| Файл | Назначение |
| --- | --- |
| [`crafttweaker_gen.rs`](src/scripts/crafttweaker_gen.rs) | ссылки ZenScript, OreDict, теги, унификация, свойства и выбор API JEI. |
| [`pack_lang.rs`](src/scripts/pack_lang.rs) | пак переводов CraftTweaker, языки сборки, LocalizedText, миграция строк, общая панель языка и совместная запись переводов KubeJS для Viewer, AStages, FTB Quests 2001 и контента с откатом. |
| [`tags.rs`](src/scripts/tags.rs) | каталог тегов, TagPatchset, .modklin/tags.json, обратный поиск и выбор генератора. |
| [`tag_view.rs`](src/scripts/tag_view.rs) | редактор тегов и предпросмотр скрипта. |
| [`unifier.rs`](src/scripts/unifier.rs) | поиск дубликатов материалов по дампу Bridge, приоритет модов, правила и генерация KubeJS/EMI и ZenScript. |
| [`unifier_view.rs`](src/scripts/unifier_view.rs) | экран унификации материалов, фоновое сканирование и предпросмотр скриптов. |
| [`startup_content.rs`](src/scripts/startup_content.rs) | новые предметы, блоки, вкладка креатива, PNG и правила правки существующих ID. Генерация modklin-content.js и modklin-modify.js. В целях правок теги запрещены, @namespace доступен только для предметов. |
| [`startup_content_view.rs`](src/scripts/startup_content_view.rs) | «Контент (startup_scripts)», формы, миниатюры PNG, выбор целей через ItemPickerWidget и предпросмотр JS и properties.zs. |
| [`viewer_tooltips.rs`](src/scripts/viewer_tooltips.rs) | правила скрытия, инфо-страниц и тултипов, фильтры, экспорт KubeJS, ZenScript и ресурсов EMI. |
| [`viewer_tooltips_view.rs`](src/scripts/viewer_tooltips_view.rs) | экран EMI / JEI, выбор целей, редактор цветных строк и предпросмотр JS и ZenScript. |
| [`tooltips.rs`](src/scripts/tooltips.rs) | распознавание прежних подсказок для переноса в modklin-notes.js и проверка безопасного пути. |
| [`astages.rs`](src/scripts/astages.rs) | стадии AStages, список ID, добавление ограничений без дублей, JSON и генерация KubeJS в IIFE. |
| [`astages_view.rs`](src/scripts/astages_view.rs) | редактор стадий, общий выбор стадии, окно ограничений рецепта и предпросмотр JS. |

## loot

Добыча

| Файл | Назначение |
| --- | --- |
| [`loot_tables.rs`](src/loot/loot_tables.rs) | чтение таблиц добычи для LootJS, категории и выбор способа сохранения датапаков. |
| [`loot_rules.rs`](src/loot/loot_rules.rs) | модель LootPatchset и хранение правил добычи. |
| [`loot_export.rs`](src/loot/loot_export.rs) | генерация LootJS 2/3 и модификаторов CraftTweaker, предупреждения. |
| [`loot_rules_view.rs`](src/loot/loot_rules_view.rs) | редактор правил LootJS и CraftTweaker, слоты предметов и предпросмотр. |

## world

Мир и игровой процесс

| Файл | Назначение |
| --- | --- |
| [`world_rules.rs`](src/world/world_rules.rs) | игровые правила, сложность и функции датапака. |
| [`world_rules_view.rs`](src/world/world_rules_view.rs) | редактор правил мира. |
| [`worldgen_rules.rs`](src/world/worldgen_rules.rs) | WorldgenPatchset, реестры Bridge, инспекция фич и детектор модовых генераторов. |
| [`worldgen_export.rs`](src/world/worldgen_export.rs) | план датапака Forge/NeoForge и синхронизация по манифесту. |
| [`worldgen_rules_view.rs`](src/world/worldgen_rules_view.rs) | «Спавн мобов и руды» в инструментах, каталог, формы и предпросмотр датапака. |
| [`starter_kit.rs`](src/world/starter_kit.rs) | стартовый набор и файлы датапака. |
| [`starter_kit_view.rs`](src/world/starter_kit_view.rs) | редактор стартового набора. |
| [`trades.rs`](src/world/trades.rs) | профессии, уровни и предложения жителей. |
| [`trade_view.rs`](src/world/trade_view.rs) | редактор торговли. |

## quests

FTB Quests

| Файл | Назначение |
| --- | --- |
| [`snbt.rs`](src/quests/snbt.rs) | типизированный SNBT, чтение, запись и шестнадцатеричные ID. |
| [`ftb_quests.rs`](src/quests/ftb_quests.rs) | дерево FTB Quests 2101/2001, команды AStages, миграция и экспорт текстов SNBT и JSON, проверка ссылок и импорт PNG. |
| [`ftb_quests_view.rs`](src/quests/ftb_quests_view.rs) | экран FTB Quests, фоновая загрузка, выбор языка сборки, главы, таблицы и выбор предметов. |
| [`ftb_quests_ui_assets.rs`](src/quests/ftb_quests_ui_assets.rs) | тема Bridge, слои форм, GUI-иконки и поиск PNG FTB Quests. |
| [`quest_canvas.rs`](src/quests/quest_canvas.rs) | холст FTB Quests, фигуры, изображения, связи и перемещение. |
| [`quest_forms.rs`](src/quests/quest_forms.rs) | переводимые поля глав, квестов, задач и наград, пресет AStages, предпросмотр описания и настройки изображения. |

## progression

Достижения и книги

| Файл | Назначение |
| --- | --- |
| [`advancements.rs`](src/progression/advancements.rs) | сканирование достижений, критерии, безопасные пути, раскладка и переводы названий и описаний для KubeJS и ресурспака modklin_advancements. |
| [`advancements_view.rs`](src/progression/advancements_view.rs) | редактор вкладок и достижений, холст, перепривязка и автораскладка. Удалять можно только пользовательские узлы Modklin. |
| [`patchouli.rs`](src/progression/patchouli.rs) | книги Patchouli, языки, категории, записи и страницы. |
| [`patchouli_view.rs`](src/progression/patchouli_view.rs) | редактор книг Patchouli. |
