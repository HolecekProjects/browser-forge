<#
.SYNOPSIS
  Packs a release build of browserutil: a zip with the executable and a SHA256SUMS file.

.DESCRIPTION
  Used by the release workflow and usable locally. Needs `target\release\browserutil.exe`,
  `target\release\browserutil-gui.exe` and `target\release\browserutil-launcher.exe`
  (`cargo build --release --locked -p browserutil-cli -p browserutil-gui -p browserutil-launcher`).
  Writes into -OutDir:
    browserutil-<Version>-windows-x64.zip      browserutil.exe, browserutil-gui.exe,
                                               browserutil-launcher.exe, README.md, LICENSE
    SHA256SUMS                                 "<sha256 hex>  <file name>", one line per file

.EXAMPLE
  powershell -File tools\package-release.ps1 -Version 0.2.0
#>
param(
    [Parameter(Mandatory = $true)][string]$Version,
    [string]$Exe = 'target\release\browserutil.exe',
    [string]$GuiExe = 'target\release\browserutil-gui.exe',
    [string]$LauncherExe = 'target\release\browserutil-launcher.exe',
    [string]$OutDir = 'dist'
)
$ErrorActionPreference = 'Stop'

if ($Version -notmatch '^\d+\.\d+\.\d+([-+][0-9A-Za-z.-]+)?$') {
    throw "Version '$Version' is not a version number like 0.1.0"
}
foreach ($f in $Exe, $GuiExe, $LauncherExe) {
    if (-not (Test-Path -LiteralPath $f -PathType Leaf)) {
        throw "$f not found: build it first (cargo build --release --locked -p browserutil-cli -p browserutil-gui -p browserutil-launcher)"
    }
}
$reported = (& $Exe --version) -join ' '
if ($reported -notmatch [regex]::Escape($Version)) {
    throw "The executable says '$reported', not version $Version"
}

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$stage = Join-Path ([IO.Path]::GetTempPath()) ("browserutil-package-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $stage | Out-Null
try {
    Copy-Item -LiteralPath $Exe -Destination (Join-Path $stage 'browserutil.exe')
    Copy-Item -LiteralPath $GuiExe -Destination (Join-Path $stage 'browserutil-gui.exe')
    Copy-Item -LiteralPath $LauncherExe -Destination (Join-Path $stage 'browserutil-launcher.exe')
    Copy-Item -LiteralPath 'README.md' -Destination (Join-Path $stage 'README.md')
    Copy-Item -LiteralPath 'LICENSE' -Destination (Join-Path $stage 'LICENSE')
    $zipName = "browserutil-$Version-windows-x64.zip"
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
