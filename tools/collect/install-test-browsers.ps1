# Installs every browser Browser Forge supports on Windows, for testing. Run in an elevated PowerShell.
# Package IDs checked against the winget community index on 2026-11-23.
$ids = @(
  "Google.Chrome", "Microsoft.Edge", "Brave.Brave", "Hibbiki.Chromium",
  "Mozilla.Firefox", "Mozilla.Firefox.DeveloperEdition", "Mozilla.Firefox.Nightly.MSIX",
  "LibreWolf.LibreWolf", "Waterfox.Waterfox", "Ablaze.Floorp", "Zen-Team.Zen-Browser", "Icecat.Icecat"
)
foreach ($id in $ids) {
  winget install --id $id --exact --silent --accept-package-agreements --accept-source-agreements
}
