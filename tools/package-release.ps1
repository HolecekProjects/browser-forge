<#
.SYNOPSIS
  Packs a release build of Browser Forge: a zip with the executable and a SHA256SUMS file.

.DESCRIPTION
  Used by the release workflow and usable locally. Needs `target\release\browser-forge.exe`,
  `target\release\browser-forge-gui.exe` and `target\release\browser-forge-launcher.exe`
  (`cargo build --release --locked -p browser-forge-cli -p browser-forge-gui -p browser-forge-launcher`).
  Writes into -OutDir:
    browser-forge-<Version>-windows-x64.zip      browser-forge.exe, browser-forge-gui.exe,
                                               browser-forge-launcher.exe, README.md, LICENSE
    SHA256SUMS                                 "<sha256 hex>  <file name>", one line per file

.EXAMPLE
  powershell -File tools\package-release.ps1 -Version 0.2.0
#>
param(
    [Parameter(Mandatory = $true)][string]$Version,
    [string]$Exe = 'target\release\browser-forge.exe',
    [string]$GuiExe = 'target\release\browser-forge-gui.exe',
    [string]$LauncherExe = 'target\release\browser-forge-launcher.exe',
    [string]$OutDir = 'dist'
)
$ErrorActionPreference = 'Stop'

if ($Version -notmatch '^\d+\.\d+\.\d+([-+][0-9A-Za-z.-]+)?$') {
    throw "Version '$Version' is not a version number like 0.1.0"
}
foreach ($f in $Exe, $GuiExe, $LauncherExe) {
    if (-not (Test-Path -LiteralPath $f -PathType Leaf)) {
        throw "$f not found: build it first (cargo build --release --locked -p browser-forge-cli -p browser-forge-gui -p browser-forge-launcher)"
    }
}
$reported = (& $Exe --version) -join ' '
if ($reported -notmatch [regex]::Escape($Version)) {
    throw "The executable says '$reported', not version $Version"
}

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$stage = Join-Path ([IO.Path]::GetTempPath()) ("browser-forge-package-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $stage | Out-Null
try {
    Copy-Item -LiteralPath $Exe -Destination (Join-Path $stage 'browser-forge.exe')
    Copy-Item -LiteralPath $GuiExe -Destination (Join-Path $stage 'browser-forge-gui.exe')
    Copy-Item -LiteralPath $LauncherExe -Destination (Join-Path $stage 'browser-forge-launcher.exe')
    Copy-Item -LiteralPath 'README.md' -Destination (Join-Path $stage 'README.md')
    Copy-Item -LiteralPath 'LICENSE' -Destination (Join-Path $stage 'LICENSE')
    $zipName = "browser-forge-$Version-windows-x64.zip"
    $zip = Join-Path $OutDir $zipName
    if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip -Force }
    Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip -CompressionLevel Optimal
    $hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    # LF line ending and no byte order mark, so `sha256sum -c` reads it too.
    [IO.File]::WriteAllText((Join-Path $OutDir 'SHA256SUMS'), "$hash  $zipName`n", (New-Object Text.UTF8Encoding($false)))
    Write-Host "Packed $zip"
    Write-Host "SHA-256 $hash"
}
finally {
    Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
}
