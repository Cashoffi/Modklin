param(
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [Parameter(Mandatory)][string]$SourceUrl
)
$ErrorActionPreference = 'Stop'

function Get-ModklinChanges([string]$File) {
    $text = Get-Content -LiteralPath (Join-Path $PSScriptRoot "../$File") -Raw -Encoding utf8
    $sections = [regex]::Split($text, '(?m)^##[ \t]+')
    $entries = @($sections | Select-Object -Skip 1 | Where-Object {
        ($_ -split '\n', 2)[0].Trim() -eq $Version
    })
    if ($entries.Count -ne 1) { throw "Expected one '## $Version' heading in $File" }
    $body = ($entries[0] -replace '^[^\n]*\n?', '').Trim()
    if (!$body) { throw "Empty changes for $Version in $File" }
    return $body
}

$english = Get-ModklinChanges 'CHANGELOG.md'
$russian = Get-ModklinChanges 'CHANGELOG.ru.md'
@"
Original author of Modklin — **Cashoffi**

[Original project](https://github.com/Cashoffi/Modklin) · [Source code for this version]($SourceUrl)

## What's new in $Version

$english

**Windows x64** — Run Setup or extract Portable to a writable folder. The standalone EXE is for the built-in updater.

---

Автор оригинального проекта Modklin — **Cashoffi**

[Оригинальный проект](https://github.com/Cashoffi/Modklin) · [Исходный код этой версии]($SourceUrl)

## Что нового в $Version

$russian

**Windows x64** — Запустите Setup или распакуйте Portable в папку с правом записи. Отдельный EXE нужен для встроенного обновления.
"@
