<#
.SYNOPSIS
  Collects facts about installed browsers so the catalog can be verified against real installs.
  Read-only: it never changes anything in the browsers' own folders.

.DESCRIPTION
  Writes a folder browser-forge-collect-<tag>-<timestamp>\ (default: next to the script) with:
    report.json        install paths, versions, registry keys, policies, profile roots,
                       Firefox profiles.ini, shortcuts (.lnk) with icon / AUMID, phase timings
    files\...          copies of Chromium "Local State" + "Preferences" and Firefox prefs.js / user.js
                       (only with -CopyProfileFiles - the copies may contain personal data, review
                       or strip them before sharing)

  Only known paths are inspected, there are no recursive scans. Every phase runs in its own job with
  a timeout, and its duration is printed, so a slow or hanging phase is easy to spot.

  Typical use for finding an unknown pref (e.g. Edge vertical tabs):
    1. .\collect-windows.ps1 -Tag before -CopyProfileFiles
    2. turn the setting on in the browser, close the browser
    3. .\collect-windows.ps1 -Tag after -CopyProfileFiles
    4. compare both folders - the diff shows the key.

.PARAMETER Tag
  Free label put into the output folder name.
.PARAMETER CopyProfileFiles
  Also copy Local State / Preferences / prefs.js of the Default profiles.
.PARAMETER OutDir
  Parent folder of the output folder. Default: the script's folder.
.PARAMETER NoZip
  Do not create the .zip (use when the copies must be cleaned first).
.PARAMETER PhaseTimeoutSec
  Timeout of every phase in seconds (default 120). A phase that exceeds it is stopped and reported.
#>
param(
  [string]$Tag = "snapshot",
  [switch]$CopyProfileFiles,
  [string]$OutDir = $PSScriptRoot,
  [switch]$NoZip,
  [int]$PhaseTimeoutSec = 120
)

$ErrorActionPreference = "SilentlyContinue"
$stamp = Get-Date -Format "yyyyMMdd-HHmmss"
$out = Join-Path $OutDir "browser-forge-collect-$Tag-$stamp"
New-Item -ItemType Directory -Force -Path $out | Out-Null

$chromium = @(
  @{ id = "chrome";        data = "$env:LOCALAPPDATA\Google\Chrome\User Data";                policy = "Google\Chrome" },
  @{ id = "chrome-beta";   data = "$env:LOCALAPPDATA\Google\Chrome Beta\User Data";           policy = "Google\Chrome" },
  @{ id = "chrome-canary"; data = "$env:LOCALAPPDATA\Google\Chrome SxS\User Data";            policy = "Google\Chrome" },
  @{ id = "edge";          data = "$env:LOCALAPPDATA\Microsoft\Edge\User Data";               policy = "Microsoft\Edge" },
  @{ id = "brave";         data = "$env:LOCALAPPDATA\BraveSoftware\Brave-Browser\User Data";  policy = "BraveSoftware\Brave" },
  @{ id = "chromium";      data = "$env:LOCALAPPDATA\Chromium\User Data";                     policy = "Chromium" }
)
$gecko = @(
  @{ id = "firefox";   root = "$env:APPDATA\Mozilla\Firefox"; policy = "Mozilla\Firefox" },
  @{ id = "librewolf"; root = "$env:APPDATA\librewolf";       policy = "LibreWolf" },
  @{ id = "waterfox";  root = "$env:APPDATA\Waterfox";        policy = "Waterfox" },
  @{ id = "floorp";    root = "$env:APPDATA\Floorp";          policy = "Floorp" },
  @{ id = "zen";       root = "$env:APPDATA\zen";             policy = "Zen" },
  @{ id = "icecat";    root = "$env:APPDATA\Mozilla\icecat";  policy = "GNU\IceCat" }
)
# Known install locations (exact paths, no searching). Each: id, dir, exe (relative to dir)
$pf = $env:ProgramFiles; $pfx = ${env:ProgramFiles(x86)}; $la = $env:LOCALAPPDATA
$installs = @(
  @{ id = "chrome";      dir = "$pf\Google\Chrome\Application";               exe = "chrome.exe" },
  @{ id = "chrome-x86";  dir = "$pfx\Google\Chrome\Application";              exe = "chrome.exe" },
  @{ id = "chrome-user"; dir = "$la\Google\Chrome\Application";                exe = "chrome.exe" },
  @{ id = "edge";        dir = "$pfx\Microsoft\Edge\Application";             exe = "msedge.exe" },
  @{ id = "brave";       dir = "$pf\BraveSoftware\Brave-Browser\Application"; exe = "brave.exe" },
  @{ id = "brave-user";  dir = "$la\BraveSoftware\Brave-Browser\Application"; exe = "brave.exe" },
  @{ id = "chromium";    dir = "$la\Chromium\Application";                    exe = "chrome.exe" },
  @{ id = "firefox";     dir = "$pf\Mozilla Firefox";                         exe = "firefox.exe" },
  @{ id = "firefox-dev"; dir = "$pf\Firefox Developer Edition";               exe = "firefox.exe" },
  @{ id = "librewolf";   dir = "$pf\LibreWolf";                               exe = "librewolf.exe" },
  @{ id = "waterfox";    dir = "$pf\Waterfox";                                exe = "waterfox.exe" },
  @{ id = "floorp";      dir = "$pf\Ablaze Floorp";                           exe = "floorp.exe" },
  @{ id = "zen";         dir = "$pf\Zen Browser";                             exe = "zen.exe" },
  @{ id = "icecat";      dir = "$pf\IceCat";                                  exe = "icecat.exe" }
)
$appPathExes = "chrome.exe", "msedge.exe", "brave.exe", "firefox.exe", "librewolf.exe", "waterfox.exe", "floorp.exe", "zen.exe", "icecat.exe"
$names = "Chrome|Edge|Brave|Chromium|Firefox|LibreWolf|Waterfox|Floorp|Zen|Ghostery|IceCat|Opera|Vivaldi|Tor Browser|Mullvad"

$ctx = @{
  out = $out; copy = [bool]$CopyProfileFiles; chromium = $chromium; gecko = $gecko; installs = $installs
  appPathExes = $appPathExes; names = $names
  desktop = [Environment]::GetFolderPath("Desktop")
}

# ---- phases: each is a scriptblock taking $c (the context) and returning its part of the report -----------------
$regTreeText = @'
function Get-RegTree($path) {
  if (-not (Test-Path $path)) { return $null }
  $result = [ordered]@{}
  $item = Get-Item $path
  foreach ($name in $item.GetValueNames()) { $result[$name] = $item.GetValue($name) }
  foreach ($sub in Get-ChildItem $path) { $result[$sub.PSChildName + "\"] = Get-RegTree $sub.PSPath }
  return $result
}
'@

$phases = [ordered]@{}

$phases["uninstall"] = { param($c)
  foreach ($hive in "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
                    "HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
                    "HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall") {
    Get-ChildItem $hive | ForEach-Object {
      $p = Get-ItemProperty $_.PSPath
      if ($p.DisplayName -match $c.names) {
        [ordered]@{ key = $_.PSPath -replace "^.*::", ""; name = $p.DisplayName; version = $p.DisplayVersion
                    publisher = $p.Publisher; install_location = $p.InstallLocation; display_icon = $p.DisplayIcon }
      }
    }
  }
}

$phases["app_paths"] = { param($c)
  foreach ($hive in "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths", "HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths") {
    foreach ($exe in $c.appPathExes) {
      $k = "$hive\$exe"
      if (Test-Path $k) { [ordered]@{ exe = $exe; path = (Get-ItemProperty $k)."(default)"; hive = $hive } }
    }
  }
}

$phases["policies"] = { param($c)
  . ([scriptblock]::Create($regTreeText))
  $policies = [ordered]@{}
  foreach ($b in ($c.chromium + $c.gecko)) {
    foreach ($hive in "HKLM:\SOFTWARE\Policies", "HKCU:\SOFTWARE\Policies") {
      $tree = Get-RegTree "$hive\$($b.policy)"
      if ($tree) { $policies["$hive\$($b.policy)"] = $tree }
    }
  }
  $policies
}

$phases["chromium"] = { param($c)
  foreach ($b in $c.chromium) {
    if (-not (Test-Path $b.data)) { continue }
    $profiles = Get-ChildItem $b.data -Directory | Where-Object { Test-Path (Join-Path $_.FullName "Preferences") } | ForEach-Object Name
    if ($c.copy) {
      $dst = Join-Path $c.out "files\$($b.id)"
      New-Item -ItemType Directory -Force -Path "$dst\Default" | Out-Null
      Copy-Item (Join-Path $b.data "Local State") $dst
      foreach ($f in "Preferences", "Secure Preferences") { Copy-Item (Join-Path $b.data "Default\$f") "$dst\Default" }
    }
    [ordered]@{ id = $b.id; user_data = $b.data; profiles = @($profiles) }
  }
}

$phases["gecko"] = { param($c)
  foreach ($b in $c.gecko) {
    if (-not (Test-Path $b.root)) { continue }
    $ini = Get-Content (Join-Path $b.root "profiles.ini") -Raw
    $inst = Get-Content (Join-Path $b.root "installs.ini") -Raw
    if ($c.copy) {
      $dst = Join-Path $c.out "files\$($b.id)"
      New-Item -ItemType Directory -Force -Path $dst | Out-Null
      Get-ChildItem (Join-Path $b.root "Profiles") -Directory | ForEach-Object {
        $pd = Join-Path $dst $_.Name
        New-Item -ItemType Directory -Force -Path $pd | Out-Null
        foreach ($f in "prefs.js", "user.js", "times.json") { Copy-Item (Join-Path $_.FullName $f) $pd }
      }
    }
    [ordered]@{ id = $b.id; root = $b.root; profiles_ini = $ini; installs_ini = $inst }
  }
}

$phases["install_dirs"] = { param($c)
  foreach ($i in $c.installs) {
    if (-not (Test-Path $i.dir)) { continue }
    $exe = Join-Path $i.dir $i.exe
    [ordered]@{
      id = $i.id; dir = $i.dir; exe = $exe; exe_exists = (Test-Path $exe)
      version = (Get-Item $exe).VersionInfo.ProductVersion
      distribution_policies = (Test-Path (Join-Path $i.dir "distribution\policies.json"))
      distribution_files = @(Get-ChildItem (Join-Path $i.dir "distribution") -File | ForEach-Object Name)
    }
  }
  # MSIX / Store packages (Firefox Nightly etc.): package manager, no folder search
  Get-AppxPackage | Where-Object { $_.Name -match $c.names } | ForEach-Object {
    [ordered]@{ id = "msix:" + $_.Name; dir = $_.InstallLocation; version = "$($_.Version)"; msix = $true; family = $_.PackageFamilyName }
  }
}

$phases["shortcuts"] = { param($c)
  $shell = New-Object -ComObject WScript.Shell
  $app = New-Object -ComObject Shell.Application
  $sm1 = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs"
  $sm2 = "$env:ProgramData\Microsoft\Windows\Start Menu\Programs"
  $dirs = @("$env:PUBLIC\Desktop", $c.desktop, $sm1, $sm2,
            "$env:APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar")
  # one level of Start Menu sub-folders named like a browser (e.g. "LibreWolf"), never deeper
  foreach ($sm in $sm1, $sm2) { $dirs += @(Get-ChildItem $sm -Directory | Where-Object { $_.Name -match $c.names } | ForEach-Object FullName) }
  foreach ($d in $dirs) {
    if (-not (Test-Path $d)) { continue }
    Get-ChildItem $d -Filter *.lnk -File | Where-Object { $_.Name -match $c.names } | ForEach-Object {
      $l = $shell.CreateShortcut($_.FullName)
      $aumid = $null
      try { $aumid = $app.NameSpace($_.DirectoryName).ParseName($_.Name).ExtendedProperty("System.AppUserModel.ID") } catch {}
      [ordered]@{ path = $_.FullName; target = $l.TargetPath; args = $l.Arguments; icon = $l.IconLocation; aumid = $aumid }
    }
  }
}

# ---- plain copy of job output ----------------------------------------------------------------------------------
# Job (de)serialization adds PSComputerName, RunspaceId and PSShowComputerName to objects, and PSPath, PSParentPath,
# PSChildName, PSDrive, PSProvider and PSSnapIn to strings that came from the file system or registry. Rebuild the
# values as plain strings, numbers, ordered dictionaries and arrays so report.json only holds real data.
function Remove-PsNoise($v) {
  if ($null -eq $v) { return $null }
  if ($v -is [string]) { return "$v" }
  if ($v -is [System.Collections.IDictionary]) {
    $o = [ordered]@{}
    foreach ($k in $v.Keys) { if ("$k" -notmatch '^(PS\w+|RunspaceId)$') { $o["$k"] = Remove-PsNoise $v[$k] } }
    return $o
  }
  if ($v -is [System.Collections.IEnumerable]) { return , @($v | ForEach-Object { Remove-PsNoise $_ }) }
  if ($v -is [ValueType]) { return $v }
  $o = [ordered]@{}
  foreach ($p in $v.PSObject.Properties) { if ($p.Name -notmatch '^(PS\w+|RunspaceId)$') { $o[$p.Name] = Remove-PsNoise $p.Value } }
  return $o
}

# ---- run every phase in a job with a timeout and a printed duration --------------------------------------------
$results = @{}
$timings = [ordered]@{}
$total = [System.Diagnostics.Stopwatch]::StartNew()
foreach ($name in $phases.Keys) {
  $sw = [System.Diagnostics.Stopwatch]::StartNew()
  Write-Host ("[{0,-12}] start" -f $name)
  $job = Start-Job -ScriptBlock ([scriptblock]::Create(
    '$ErrorActionPreference="SilentlyContinue"; $regTreeText = $args[2]; & ([scriptblock]::Create($args[0])) $args[1]')) `
    -ArgumentList $phases[$name].ToString(), $ctx, $regTreeText
  if (Wait-Job $job -Timeout $PhaseTimeoutSec) {
    $results[$name] = @(Receive-Job $job | ForEach-Object { Remove-PsNoise $_ })
    Write-Host ("[{0,-12}] done in {1:N1}s ({2} items)" -f $name, $sw.Elapsed.TotalSeconds, $results[$name].Count)
    $timings[$name] = [math]::Round($sw.Elapsed.TotalSeconds, 1)
  } else {
    Stop-Job $job
    $results[$name] = @()
    Write-Host ("[{0,-12}] TIMEOUT after {1}s - phase stopped, its data is missing from the report" -f $name, $PhaseTimeoutSec) -ForegroundColor Red
    $timings[$name] = "timeout"
  }
  Remove-Job $job -Force
}
Write-Host ("total {0:N1}s" -f $total.Elapsed.TotalSeconds)

$policiesOut = if ($results["policies"].Count) { $results["policies"][0] } else { $null }
$report = [ordered]@{
  collected = (Get-Date).ToString("o"); tag = $Tag
  os = (Get-CimInstance Win32_OperatingSystem | Select-Object Caption, Version, BuildNumber)
  domain_joined = (Get-CimInstance Win32_ComputerSystem).PartOfDomain
  phase_seconds = $timings
  uninstall = $results["uninstall"]; app_paths = $results["app_paths"]; install_dirs = $results["install_dirs"]
  policies = $policiesOut; chromium = $results["chromium"]; gecko = $results["gecko"]; shortcuts = $results["shortcuts"]
}
$report | ConvertTo-Json -Depth 12 | Set-Content -Encoding UTF8 (Join-Path $out "report.json")
if ($NoZip) { Write-Host "Done (no zip): $out" }
else { Compress-Archive -Path "$out\*" -DestinationPath "$out.zip" -Force; Write-Host "Done: $out.zip" }
