# Modklin

[English](README.md) · **Русский**

Modklin — **редактор сборок Minecraft Java для Prism Launcher под Windows x64**. Находите недостающие зависимости, редактируйте квесты и меняйте рецепты в своей сборке. Для локальной работы аккаунт GitHub не нужен.

[Выпуски приложения](https://github.com/Cashoffi/Modklin/releases) · [Modklin Dumper](https://github.com/Cashoffi/Modklin-dumper/blob/main/README.ru.md) · [История изменений](https://github.com/Cashoffi/Modklin/blob/main/CHANGELOG.ru.md) · [Карта проекта](https://github.com/Cashoffi/Modklin/blob/main/PROJECT_MAP.ru.md) · [Лицензия](LICENSE.ru.md)

Автор оригинального проекта Modklin — **Cashoffi** · [Оригинальный проект](https://github.com/Cashoffi/Modklin) · [Исходники по выпускам](https://github.com/Cashoffi/Modklin/releases)

## Первый запуск

1. В разделе [Releases](https://github.com/Cashoffi/Modklin/releases) выберите **Setup** или **Portable**. Если готовых выпусков ещё нет, приложение можно [собрать из исходников](#сборка-для-windows-x64).
2. Запустите установщик или распакуйте архив Portable в папку с правом записи и откройте `Modklin.exe`. Оставьте файл `Modklin.portable` рядом с программой. Переносная версия хранит настройки и кэш иконок в папке `Data`.
3. В Modklin нажмите **Открыть экземпляр Prism Launcher** и выберите папку экземпляра. Уже можно проверять моды, читать логи, редактировать конфиги и квесты.

**Хотите увидеть рецепты, которые загрузила игра?** Сделайте снимок этого экземпляра с помощью [Modklin Dumper](#как-подключить-modklin-dumper).

## Возможности

| Задача | Инструменты |
| --- | --- |
| Найти причину сбоя | Поиск дубликатов модов, недостающих зависимостей и конфликтов версий. Разбор отчётов о сбоях и логов KubeJS. |
| Изменить рецепты и теги | Каталог из снимка игры, просмотр входов и выходов машин, правка доступных рецептов по точному ID. |
| Продумать прогрессию | Редактор глав FTB Quests, связи между достижениями и записи в книгах Patchouli. |
| Изменить игровой процесс | Правила добычи, торговля жителей, стартовый набор и правила мира. |
| Настроить запуск | Подбор Java и объёма памяти, сравнение прогнозов FPS. |
| Вести историю изменений | Поиск по конфигам, сохранение версий через Git и синхронизация с GitHub по желанию. |

## Как подключить Modklin Dumper

[Modklin Dumper](https://github.com/Cashoffi/Modklin-dumper/blob/main/README.ru.md) — клиентский мод для редактора. Из его снимка Modklin получает рецепты, теги и иконки предметов, а также данные для поиска аналогов материалов. Полнота снимка зависит от состава сборки и установленного просмотрщика рецептов.

1. Выберите [выпуск Dumper](https://github.com/Cashoffi/Modklin-dumper/releases) для вашей версии Minecraft и загрузчика. Поместите **один подходящий JAR** в папку `mods` экземпляра. Для Fabric также установите Fabric API.
2. Откройте одиночный мир в этом экземпляре. **Если старый снимок нужен, сохраните его копию.** Полная выгрузка заменяет содержимое `.modklin/dump/` в игровой папке.
3. Введите в чате `/modklin dump` и дождитесь сообщения о завершении, оставаясь в мире.
4. Откройте тот же экземпляр в Modklin. После изменения модов, рецептов или скриптов повторите полную выгрузку. Если изменился только ресурспак, обновите иконки командой `/modklin dump icons`.

**Для вашей версии ещё нет готового JAR?** В инструкциях ниже описана сборка Dumper из исходников. Локальными инструментами Modklin можно пользоваться и без снимка.

Если не хватает категорий машин, сверьте версию просмотрщика рецептов с инструкцией для вашей версии игры. При неполной выгрузке проверьте раздел `capabilities` в файле `.modklin/dump/manifest.json`.

## Совместимость

В таблице указаны встроенные генераторы скриптов Modklin. В столбце **Инструкция Dumper** собраны ссылки на установку мода для каждой версии. Прочерк означает, что отдельного генератора или инструкции нет. Работа в игре проверена не для всех сочетаний.

Для выполнения скриптов установите выбранный мод и дополнения, которые нужны вашим правилам. В режиме «Только датапак» генерация скриптов отключена.

| Minecraft Java | Forge | Fabric | NeoForge | Инструкция Dumper |
| --- | --- | --- | --- | --- |
| 1.12.2 | CraftTweaker | — | — | [Установка · 1.12.2](https://github.com/Cashoffi/Modklin-dumper/blob/1.12.2/README.ru.md) |
| 1.16.5 | KubeJS, CraftTweaker | KubeJS | — | [Установка · 1.16.5](https://github.com/Cashoffi/Modklin-dumper/blob/1.16.5/README.ru.md) |
| 1.18.2 | KubeJS, CraftTweaker | KubeJS, CraftTweaker | — | [Установка · 1.18.2](https://github.com/Cashoffi/Modklin-dumper/blob/1.18.2/README.ru.md) |
| 1.19.2 | KubeJS, CraftTweaker | KubeJS, CraftTweaker | — | [Установка · 1.19.2](https://github.com/Cashoffi/Modklin-dumper/blob/1.19.2/README.ru.md) |
| 1.20.1 | KubeJS, CraftTweaker | KubeJS, CraftTweaker | — | [Установка · 1.20.1](https://github.com/Cashoffi/Modklin-dumper/blob/1.20.1/README.ru.md) |
| 1.21.1 | — | CraftTweaker | KubeJS, CraftTweaker | [Установка · 1.21.1](https://github.com/Cashoffi/Modklin-dumper/blob/1.21.1/README.ru.md) |
| 26.1.2 | — | — | KubeJS | — |

## Обратная связь

[Проверьте открытые обращения](https://github.com/Cashoffi/Modklin/issues) или [создайте новое обращение](https://github.com/Cashoffi/Modklin/issues/new/choose). Перед публикацией удалите из логов личные пути, данные аккаунта и токены.

## Условия распространения

Modklin можно бесплатно использовать, изменять и распространять.
Продажа приложения и его производных версий запрещена. При распространении
укажите Cashoffi как автора оригинального проекта, дайте ссылку на оригинал
и откройте полный исходный код своей версии по прямой бесплатной ссылке.
Личные изменения публиковать не требуется. Полные условия — в [LICENSE](LICENSE.ru.md).
Лицензии сторонних компонентов сохраняют силу.

## Сборка для Windows x64

Установите стабильный Rust для `x86_64-pc-windows-msvc`, Visual Studio Build
Tools с поддержкой C++ и Windows SDK. В корне проекта выполните команды
в PowerShell 7. Cargo загрузит зависимости указанных в `Cargo.lock` версий.

```powershell
cargo test --locked -- --test-threads=1
cargo build --locked --release
./packaging/package.ps1
```

Программа появится в `target/release/modklin.exe`, а установщик и архив
Portable — в `target/dist` в папке с номером версии. Скрипт упаковки
загружает компилятор Inno Setup и проверяет его подпись.
