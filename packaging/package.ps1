param([string]$Binary = 'target/release/modklin.exe')
Set-Location (Split-Path $PSScriptRoot)
$ErrorActionPreference='Stop'
$root=(Get-Location).Path
$compiler=Join-Path $root 'target/inno/ISCC.exe'
if (!(Test-Path -LiteralPath $compiler)) {
    $installer=Join-Path $root 'target/innosetup-7.1.1-x64.exe'
    Invoke-WebRequest 'https://github.com/jrsoftware/issrc/releases/download/is-7_1_1/innosetup-7.1.1-x64.exe' -OutFile $installer
    if ((Get-FileHash $installer -Algorithm SHA256).Hash -ne '8a5a6711c3766a6e5fb74f280ba0e3551e719ce94538d901fdbd1f8f9920b3f0') { throw 'Inno Setup hash mismatch' }
    $signature=Get-AuthenticodeSignature $installer
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch 'Pyrsys B\.V\.') { throw "Unexpected signature: $($signature.Status) $($signature.SignerCertificate.Subject)" }
    $argsInno='/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CURRENTUSER /PORTABLE=1 /NOICONS /TASKS="" /DIR="' + (Split-Path $compiler) + '"'
    $p=Start-Process -FilePath $installer -ArgumentList $argsInno -WindowStyle Hidden -Wait -PassThru
    if ($p.ExitCode -ne 0) { throw 'Inno Setup extraction failed' }
}

$metadata = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
$version = $metadata.packages[0].version
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw 'Expected a stable version in Cargo.toml' }
$exe = (Get-Item -LiteralPath $Binary).FullName
function Assert-ModklinMetadata([string]$Path) {
    $info = (Get-Item -LiteralPath $Path).VersionInfo
    if ($info.ProductName.Trim() -ne 'Modklin' -or
        $info.CompanyName.Trim() -ne 'Cashoffi' -or
        $info.FileVersion.Trim() -ne "$version.0" -or
        $info.ProductVersion.Trim() -ne $version -or
        [string]::IsNullOrWhiteSpace($info.FileDescription) -or
        [string]::IsNullOrWhiteSpace($info.LegalCopyright)) {
        throw "Unexpected Windows version information in $Path"
    }
}
Assert-ModklinMetadata $exe
if ((Get-Item -LiteralPath $exe).Length -gt 128MB) { throw 'Executable exceeds the updater limit' }
$out = (New-Item -ItemType Directory -Force -Path "target/dist/$version").FullName
$stage = (New-Item -ItemType Directory -Path "target/portable-$([guid]::NewGuid())").FullName
New-Item -ItemType Directory -Path "$stage/assets" | Out-Null
Copy-Item -LiteralPath $exe -Destination "$stage/Modklin.exe"
$documents = 'LICENSE.md', 'LICENSE.ru.md', 'README.md', 'README.ru.md'
Copy-Item -LiteralPath $documents -Destination $stage
$sourceRepo = $metadata.packages[0].repository
if ($env:GITHUB_ACTIONS -eq 'true') { $sourceRepo = "$env:GITHUB_SERVER_URL/$env:GITHUB_REPOSITORY" }
$notice = @(
    'Original Modklin author - Cashoffi'
    'Original project - https://github.com/Cashoffi/Modklin'
    "Source code for this version - $sourceRepo/tree/v$version"
    'Modklin License 1.0 - see LICENSE.md'
    ''
    'Автор оригинального проекта Modklin — Cashoffi'
    'Оригинальный проект — https://github.com/Cashoffi/Modklin'
    "Исходный код этой версии — $sourceRepo/tree/v$version"
    'Лицензия Modklin 1.0 — см. LICENSE.ru.md'
)
$notice | Set-Content -LiteralPath "$stage/NOTICE.txt" -Encoding utf8
$notice | Set-Content -LiteralPath "$out/NOTICE.txt" -Encoding utf8
Copy-Item -LiteralPath $documents -Destination $out
Copy-Item -LiteralPath assets/Tiny5-OFL.txt,assets/Onest-OFL.txt,assets/fonts.md,assets/prism-icons.md -Destination "$stage/assets"
New-Item -ItemType File -Path "$stage/Modklin.portable" | Out-Null
Compress-Archive -Path "$stage/*" -DestinationPath "$out/Modklin-Portable-$version-x64.zip" -Force
Copy-Item -LiteralPath $exe -Destination "$out/Modklin-windows-x86_64.exe"
& $compiler /Qp "/DAppVersion=$version" "/DBinary=$exe" "/DNotice=$stage/NOTICE.txt" "/O$out" "$root/packaging/Modklin.iss"
if ($LASTEXITCODE) { throw 'Setup build failed' }
Assert-ModklinMetadata "$out/Modklin-Setup-$version-x64.exe"
Write-Host "Modklin $version packages: $out"
