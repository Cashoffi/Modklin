# Modklin

A local Minecraft Java modpack editor for Prism Launcher on Windows.

**English** · [Русский](README.ru.md) · [Releases](https://github.com/Cashoffi/Modklin/releases) · [License](LICENSE.md) · [Project map](https://github.com/Cashoffi/Modklin/blob/main/PROJECT_MAP.md)

- **Original author of Modklin** — Cashoffi
- **Original project** — https://github.com/Cashoffi/Modklin
- **Release sources** — https://github.com/Cashoffi/Modklin/releases

Each release page links to the source code for that exact version.

## Getting started

- **Setup** — Run the installer and start Modklin.
- **Portable** — Extract the ZIP to a writable folder and run `Modklin.exe`.
  Keep `Modklin.portable` next to the executable. Settings and cached icons
  are stored in the `Data` folder.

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
