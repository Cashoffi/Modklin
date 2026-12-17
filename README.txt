Modklin
Локальный редактор сборок Minecraft Java для Prism Launcher под Windows.

Автор оригинального проекта Modklin — Cashoffi
Оригинальный проект — https://github.com/Cashoffi/Modklin
Исходники выпусков — https://github.com/Cashoffi/Modklin/releases
На странице каждого выпуска указана ссылка на код именно этой версии.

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
