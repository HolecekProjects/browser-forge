<#
.SYNOPSIS
  Installs browserutil for the current user: downloads a release, checks its SHA-256, copies it.

.DESCRIPTION
  No administrator rights needed. Steps:
    1. get the release zip and its SHA256SUMS (from GitHub Releases, or from -ZipPath / -SumsPath),
    2. refuse to go on unless the zip's SHA-256 is the one listed in SHA256SUMS,
    3. unpack it into a temporary folder and check that the executable runs,
    4. copy browserutil.exe and the window, browserutil-gui.exe, to -InstallDir (existing ones are
       kept as .old), and add a "browserutil" shortcut to the Start menu (not with -NoStartMenu).
  The user PATH is changed only with -AddToPath. Nothing else on the machine is touched; the
  settings browserutil writes later are recorded in %LOCALAPPDATA%\browserutil and can be reverted.

  The checksum file comes from the same place as the zip, so it protects against a damaged or
  mismatched download, not against someone who controls the release. To be sure, compare the SHA-256
  printed here with the one published in the release notes.

.PARAMETER Version
  Release to install, like 0.1.0. Default: the latest release.
.PARAMETER Repo
  GitHub repository (owner/name). Default: HolecekProjects/browserutil.
.PARAMETER InstallDir
  Default: %LOCALAPPDATA%\Programs\browserutil.
.PARAMETER ZipPath
  Use this zip instead of downloading (together with -SumsPath).
.PARAMETER SumsPath
  Use this SHA256SUMS file instead of downloading.
.PARAMETER AddToPath
  Add -InstallDir to the user PATH.
.PARAMETER NoStartMenu
  Do not add the Start menu shortcut of the window.
.PARAMETER EnvKeyForTest
  For tests only: the registry key below HKCU that holds the user PATH (default: Environment).
.PARAMETER Uninstall
  Remove browserutil.exe (and browserutil.exe.old) from -InstallDir and its entry from the user PATH.
  The state and backups in %LOCALAPPDATA%\browserutil stay: revert your changes first.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File install.ps1 -AddToPath
.EXAMPLE
  powershell -File install.ps1 -ZipPath .\browserutil-0.1.0-windows-x64.zip -SumsPath .\SHA256SUMS
#>
[CmdletBinding()]
param(
    [string]$Version,
    [string]$Repo = 'HolecekProjects/browserutil',
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'Programs\browserutil'),
    [string]$ZipPath,
    [string]$SumsPath,
    [switch]$AddToPath,
    [switch]$NoStartMenu,
    [switch]$Uninstall,
    [string]$EnvKeyForTest = 'Environment'
)
$ErrorActionPreference = 'Stop'
try { [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12 } catch { }

function Test-SamePath([string]$a, [string]$b) {
    $x = [IO.Path]::GetFullPath($a).TrimEnd('\')
    $y = [IO.Path]::GetFullPath($b).TrimEnd('\')
    return [string]::Equals($x, $y, [StringComparison]::OrdinalIgnoreCase)
}

# The user PATH is read and written as the registry holds it (HKCU\Environment, type REG_EXPAND_SZ,
# `%VAR%` entries unexpanded). [Environment]::SetEnvironmentVariable would store the expanded text
# as REG_SZ and so change the other entries. -EnvKeyForTest points the functions at a scratch key.
function Get-UserPathEntries {
    $k = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($EnvKeyForTest)
    if (-not $k) { return @() }
    try { $raw = [string]$k.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames) }
    finally { $k.Close() }
    if ([string]::IsNullOrEmpty($raw)) { return @() }
    return @($raw -split ';' | Where-Object { $_ -ne '' })
}

function Set-UserPathEntries([string[]]$entries) {
    $k = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($EnvKeyForTest)
    try { $k.SetValue('Path', ($entries -join ';'), [Microsoft.Win32.RegistryValueKind]::ExpandString) }
    finally { $k.Close() }
}

$StartMenuLink = Join-Path ([Environment]::GetFolderPath('Programs')) 'browserutil.lnk'

if ($Uninstall) {
    foreach ($name in 'browserutil.exe', 'browserutil.exe.old', 'browserutil-gui.exe', 'browserutil-gui.exe.old') {
        $f = Join-Path $InstallDir $name
        if (Test-Path -LiteralPath $f) { Remove-Item -LiteralPath $f -Force; Write-Host "Removed $f" }
    }
    if (Test-Path -LiteralPath $StartMenuLink) { Remove-Item -LiteralPath $StartMenuLink -Force; Write-Host "Removed $StartMenuLink" }
    if ((Test-Path -LiteralPath $InstallDir) -and -not (Get-ChildItem -LiteralPath $InstallDir -Force)) {
        Remove-Item -LiteralPath $InstallDir -Force
    }
    $entries = @(Get-UserPathEntries)
    $kept = @($entries | Where-Object { -not (Test-SamePath $_ $InstallDir) })
    if ($kept.Count -ne $entries.Count) {
        Set-UserPathEntries $kept
        Write-Host 'Removed the folder from the user PATH.'
    }
    Write-Host 'Done. The state and backups in %LOCALAPPDATA%\browserutil were left alone.'
    return
}

if ([bool]$ZipPath -ne [bool]$SumsPath) { throw 'Give both -ZipPath and -SumsPath, or neither.' }

$work = Join-Path ([IO.Path]::GetTempPath()) ('browserutil-install-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work | Out-Null
try {
    if ($ZipPath) {
        $zip = (Resolve-Path -LiteralPath $ZipPath).Path
        $sums = (Resolve-Path -LiteralPath $SumsPath).Path
    }
    else {
        if (-not $Version) {
            Write-Host "Looking up the latest release of $Repo ..."
            $latest = Invoke-RestMethod -UseBasicParsing -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{ 'User-Agent' = 'browserutil-install' }
            $Version = ([string]$latest.tag_name).TrimStart('v')
        }
        if ($Version -notmatch '^\d+\.\d+\.\d+([-+][0-9A-Za-z.-]+)?$') { throw "'$Version' is not a version number like 0.1.0" }
        $zipName = "browserutil-$Version-windows-x64.zip"
        $base = "https://github.com/$Repo/releases/download/v$Version"
        $zip = Join-Path $work $zipName
        $sums = Join-Path $work 'SHA256SUMS'
        Write-Host "Downloading $zipName ..."
        Invoke-WebRequest -UseBasicParsing -Uri "$base/$zipName" -OutFile $zip -Headers @{ 'User-Agent' = 'browserutil-install' }
        Invoke-WebRequest -UseBasicParsing -Uri "$base/SHA256SUMS" -OutFile $sums -Headers @{ 'User-Agent' = 'browserutil-install' }
    }

    # 2. The checksum: the line of SHA256SUMS that names this zip must match its real SHA-256.
    $zipFile = Split-Path -Leaf $zip
    $expected = $null
    $found = 0
    foreach ($l in Get-Content -LiteralPath $sums) {
        if ($l -match '^\s*([0-9A-Fa-f]{64})\s+\*?(.+?)\s*$' -and $Matches[2] -eq $zipFile) {
            $expected = $Matches[1].ToLowerInvariant()
            $found++
        }
    }
    if ($found -ne 1) { throw "SHA256SUMS has no (or more than one) entry for $zipFile. Nothing was installed." }
    $actual = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actual -ne $expected) {
        throw "SHA-256 mismatch for $zipFile`n  expected $expected`n  found    $actual`nNothing was installed."
    }
    Write-Host "SHA-256 ok: $actual"

    # 3. Unpack somewhere private and check that it runs.
    $unpacked = Join-Path $work 'unpacked'
    Expand-Archive -LiteralPath $zip -DestinationPath $unpacked
    $exe = Join-Path $unpacked 'browserutil.exe'
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw 'The zip has no browserutil.exe. Nothing was installed.' }
    $says = (& $exe --version) -join ' '
    if ($LASTEXITCODE -ne 0 -or $says -notmatch 'browserutil') { throw "The executable does not run as expected ('$says'). Nothing was installed." }

    # 4. Install.
    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    $target = Join-Path $InstallDir 'browserutil.exe'
    if (Test-Path -LiteralPath $target) {
        Copy-Item -LiteralPath $target -Destination ($target + '.old') -Force
    }
    Copy-Item -LiteralPath $exe -Destination $target -Force
    Write-Host "Installed $says to $target"

    # The window, when the release has it (0.2.0 and later).
    $gui = Join-Path $unpacked 'browserutil-gui.exe'
    if (Test-Path -LiteralPath $gui -PathType Leaf) {
        $guiTarget = Join-Path $InstallDir 'browserutil-gui.exe'
        if (Test-Path -LiteralPath $guiTarget) {
            Copy-Item -LiteralPath $guiTarget -Destination ($guiTarget + '.old') -Force
        }
        Copy-Item -LiteralPath $gui -Destination $guiTarget -Force
        Write-Host "Installed the window to $guiTarget"
        if (-not $NoStartMenu) {
            $shell = New-Object -ComObject WScript.Shell
            $link = $shell.CreateShortcut($StartMenuLink)
            $link.TargetPath = $guiTarget
            $link.WorkingDirectory = $InstallDir
            $link.Description = 'browserutil: browser settings'
            $link.Save()
            Write-Host "Added the Start menu shortcut $StartMenuLink"
        }
    }

    if ($AddToPath) {
        $entries = @(Get-UserPathEntries)
        if (-not ($entries | Where-Object { Test-SamePath $_ $InstallDir })) {
            Set-UserPathEntries ($entries + $InstallDir)
            Write-Host 'Added the folder to the user PATH. Programs started from now on by Explorer see it after you sign out and in again; a new terminal started from a program that already runs may not.'
        }
    }
    else {
        Write-Host "Not added to PATH. Run it as: `"$target`"   (or run this script again with -AddToPath)"
    }
}
finally {
    Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
}
