English / Русский ниже

Modklin
A local Minecraft Java modpack editor for Prism Launcher on Windows.

Original author of Modklin — Cashoffi
Original project — https://github.com/Cashoffi/Modklin
Release sources — https://github.com/Cashoffi/Modklin/releases
Each release page links to the source code for that exact version.

Getting started

Run Setup to install Modklin, or extract the Portable ZIP to a writable
folder and start Modklin.exe. Keep Modklin.portable next to the executable.
The portable edition stores settings and cached icons in the Data folder.

Distribution terms

You may use, modify and distribute Modklin free of charge. Selling Modklin
or its derivatives is prohibited. When distributing a version, credit
Cashoffi as the original author, link to the original project and provide
a direct link to the complete source code of your version, publicly
available free of charge. You may keep personal changes private.
See LICENSE for the full terms. Third-party licenses remain in effect.

Building for Windows x64

Install stable Rust for x86_64-pc-windows-msvc, Visual Studio Build Tools
with C++ support and the Windows SDK. Run these commands in PowerShell
from the project root. Cargo downloads the versions listed in Cargo.lock.

    cargo test --locked -- --test-threads=1
    cargo build --locked --release
    ./packaging/package.ps1

The executable is written to target/release/modklin.exe. The installer
and Portable ZIP are in a versioned folder under target/dist. Packaging
requires PowerShell 7. The script downloads the Inno Setup compiler and
verifies its signature.


Русский / English above

Modklin
Локальный редактор сборок Minecraft Java для Prism Launcher под Windows.

Автор оригинального проекта Modklin — Cashoffi
Оригинальный проект — https://github.com/Cashoffi/Modklin
Исходники выпусков — https://github.com/Cashoffi/Modklin/releases
На странице каждого выпуска указана ссылка на код именно этой версии.

Первый запуск

Запустите Setup для установки Modklin или распакуйте архив Portable
в папку с правом записи и запустите Modklin.exe. Оставьте файл
Modklin.portable рядом с программой. Переносная версия хранит настройки
и кэш иконок в папке Data.

Условия распространения

Modklin можно бесплатно использовать, изменять и распространять.
Продажа приложения и его производных версий запрещена. При распространении
укажите Cashoffi как автора оригинального проекта, дайте ссылку на оригинал
и откройте полный исходный код своей версии по прямой бесплатной ссылке.
Личные изменения публиковать не требуется. Полные условия — в LICENSE.
Лицензии сторонних компонентов сохраняют силу.

Сборка для Windows x64

Установите стабильный Rust для x86_64-pc-windows-msvc, Visual Studio Build
Tools с поддержкой C++ и Windows SDK. В корне проекта выполните команды
в PowerShell. Cargo загрузит зависимости указанных в Cargo.lock версий.

    cargo test --locked -- --test-threads=1
    cargo build --locked --release
    ./packaging/package.ps1

Программа появится в target/release/modklin.exe, а установщик и архив
Portable — в target/dist в папке с номером версии. Для упаковки нужен
PowerShell 7. Скрипт загружает компилятор Inno Setup и проверяет его подпись.
