# Reads shortcuts for the verification: target, arguments, description, icon location, SHA-256,
# and (with -IconDir) the icon Windows shows for each, saved as PNG. Reads only (the PNGs go to
# -IconDir).
#
#   powershell -File tools/verify/lnk.ps1 -Paths a.lnk,b.lnk [-IconDir C:\out]
param(
    [Parameter(Mandatory = $true)][string[]]$Paths,
    [string]$IconDir = ''
)
$ErrorActionPreference = 'Stop'
# Czech descriptions survive the trip to Python.
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName System.Drawing
$shell = New-Object -ComObject WScript.Shell
$out = @()
$i = 0
foreach ($p in $Paths) {
    $i++
    if (-not (Test-Path -LiteralPath $p)) {
        $out += [pscustomobject]@{ path = $p; exists = $false }
        continue
    }
    $l = $shell.CreateShortcut($p)
    $png = $null
    if ($IconDir) {
        try {
            $loc = $l.IconLocation
            $file = ($loc -split ',')[0]
            if (-not $file -or -not (Test-Path -LiteralPath $file)) { $file = $l.TargetPath }
            $ico = [System.Drawing.Icon]::ExtractAssociatedIcon($file)
            $png = Join-Path $IconDir ("icon-$i.png")
            $ico.ToBitmap().Save($png, [System.Drawing.Imaging.ImageFormat]::Png)
        } catch { $png = $null }
    }
    $out += [pscustomobject]@{
        path = $p; exists = $true; target = $l.TargetPath; arguments = $l.Arguments
        description = $l.Description; icon = $l.IconLocation
        sha256 = (Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash.ToLower(); png = $png
    }
}
$out | ConvertTo-Json -Depth 3
