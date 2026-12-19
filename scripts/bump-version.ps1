<#
.SYNOPSIS
    Sets the project version to the current time in Argentina (UTC-3).

.DESCRIPTION
    The version is the build time formatted as yyyy.MMdd.HHmm, for example
    2026.1216.1430. That shape is a valid semantic version, so Cargo and Tauri
    accept it unchanged. Run this before every commit so each commit carries
    its own build number.

    The VERSION file is the single source of truth. The Rust app embeds it at
    compile time. Cargo and Tauri require a semantic version, which forbids
    leading zeros, so they receive the same numbers without them: version
    2026.0105.0703 is written to them as 2026.105.703. Both forms sort in
    build order.
#>
[CmdletBinding()]
param(
    # Only print the version that would be written.
    [switch]$DryRun
)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
# Argentina Standard Time is UTC-3 all year (no daylight saving).
$argentinaNow = [DateTime]::UtcNow.AddHours(-3)
$version = $argentinaNow.ToString('yyyy.MMdd.HHmm')

if ($DryRun) {
    Write-Output $version
    return
}

# Semantic version for Cargo and Tauri: same numbers, no leading zeros.
$semver = '{0}.{1}.{2}' -f $argentinaNow.ToString('yyyy'), [int]$argentinaNow.ToString('MMdd'), [int]$argentinaNow.ToString('HHmm')

function Set-VersionInFile {
    param([string]$Path, [string]$Pattern)

    $fullPath = Join-Path $root $Path
    $content = [System.IO.File]::ReadAllText($fullPath)
    if ($content -notmatch $Pattern) {
        throw "No version field matching '$Pattern' was found in $Path"
    }
    $updated = [regex]::Replace($content, $Pattern, { param($m) $m.Value -replace '\d+\.\d+\.\d+', $semver }, 1)
    [System.IO.File]::WriteAllText($fullPath, $updated, [System.Text.UTF8Encoding]::new($false))
}

[System.IO.File]::WriteAllText((Join-Path $root 'VERSION'), "$version", [System.Text.UTF8Encoding]::new($false))

if (Test-Path (Join-Path $root 'src-tauri/Cargo.toml')) {
    Set-VersionInFile 'src-tauri/Cargo.toml' '(?m)^version\s*=\s*"\d+\.\d+\.\d+"'
}
if (Test-Path (Join-Path $root 'src-tauri/Cargo.lock')) {
    # Otherwise the lock keeps the previous version until the next build.
    Set-VersionInFile 'src-tauri/Cargo.lock' '(?m)^name = "macropad"\r?\nversion = "\d+\.\d+\.\d+"'
}
if (Test-Path (Join-Path $root 'src-tauri/tauri.conf.json')) {
    Set-VersionInFile 'src-tauri/tauri.conf.json' '"version"\s*:\s*"\d+\.\d+\.\d+"'
}

Write-Output $version
