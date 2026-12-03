# Raw inventories

Machine-readable lists of **everything** each browser lets you configure, generated from upstream sources. The curated catalog in `catalog/` is built by hand from these; `tools/inventory.py check` keeps the two in sync.

| File | Content |
|---|---|
| `chromium-policies.csv` | Every Chromium/Chrome policy definition: group, caption, type, desktop platforms, status (`removed` / `deprecated` / live), tags, `cloud_only` (`yes` = only cloud management can set it; a registry value is ignored), `replaced_by` (policies a deprecated policy's text points to) |
| `msedge.admx` | The official Microsoft Edge administrative template, unmodified (source of `edge-policies.csv`; see [Edge policy templates](#edge-policy-templates)) |
| `edge-policies.csv` | Every Edge policy defined for **Windows** in `msedge.admx`: group, class, value type and range, levels (`mandatory` / `recommended`), `supportedOn` reference, status (`obsolete` / `deprecated` / live) |
| `brave-policies.csv` | Brave-only policies (same columns as `chromium-policies.csv`) |
| `firefox-policies.csv` | Every Firefox enterprise policy with category |
| `firefox-default-prefs.csv` | Every pref Firefox defines (StaticPrefList.yaml, all.js, firefox.js) with its default |
| `chromium-flags.csv` | Every chrome://flags entry in `about_flags.cc` with its value type and choices |
| `ungoogled-flags.csv` | ungoogled-chromium's extra flags (from its patches) with type and choice order |
| `gecko-prefs.csv` | Prefs set by arkenfox, Betterfox (Securefox/Fastfox/Peskyfox/Smoothfox), LibreWolf and Zen, with section and whether active or commented out |

Snapshot dates and commits: see [docs/RESEARCH.md](../docs/RESEARCH.md#1-sources).

## Refresh

```sh
mkdir -p ~/src && cd ~/src
git clone --depth 1 --filter=blob:none --sparse https://github.com/chromium/chromium
git -C chromium sparse-checkout set components/policy/resources/templates/policy_definitions
git clone --depth 1 --filter=blob:none --sparse https://github.com/brave/brave-core
git -C brave-core sparse-checkout set components/policy/resources/templates/policy_definitions
git clone --depth 1 --filter=blob:none --sparse https://github.com/mozilla-firefox/firefox
git -C firefox sparse-checkout set --no-cone /modules/libpref/init/StaticPrefList.yaml /modules/libpref/init/all.js /browser/app/profile/firefox.js
git clone --depth 1 https://github.com/mozilla/enterprise-admin-reference ff-admin
git clone --depth 1 https://github.com/arkenfox/user.js
git clone --depth 1 https://github.com/yokoffing/Betterfox
git clone --depth 1 https://codeberg.org/librewolf/settings librewolf-settings
git clone --depth 1 --filter=blob:none --sparse https://github.com/zen-browser/desktop desktop-zen-browser
git -C desktop-zen-browser sparse-checkout set prefs

cd /path/to/browser-forge
python3 tools/inventory.py ~/src     # rebuild the CSVs (Edge's comes from research/msedge.admx)
python3 tools/inventory.py edge-admx # rebuild only research/edge-policies.csv
python3 tools/inventory.py chromium-policies ~/src   # rebuild only chromium-/brave-policies.csv
python3 tools/inventory.py check     # catalog names vs. inventories
python3 tools/inventory.py check-extensions   # extension IDs vs. live Chrome / Edge / AMO stores
```

The Chromium clone also needs these files for the flags inventory and the source references in
the catalog: `git -C chromium sparse-checkout add /chrome/browser/about_flags.cc /chrome/common/pref_names.h /chrome/browser/prefs/chrome_pref_service_factory.cc`.
ungoogled-chromium: `git clone --depth 1 https://github.com/ungoogled-software/ungoogled-chromium`.

## Data from real installs

`tools/collect/collect-windows.ps1` (read-only) dumps install paths, versions, registry policies,
profile roots, `profiles.ini` and shortcuts (icon, AUMID), and with `-CopyProfileFiles` copies
`Local State` / `Preferences` / `prefs.js`. Run it before and after toggling a setting to find its key.

`check` exits non-zero when the catalog uses a policy that is unknown, removed or obsolete upstream. It warns about deprecated policies, Firefox prefs that neither Firefox nor the reference configs define, and Chromium policies in a shared `chromium:` block that Edge does not implement. It errors when a Chromium policy is `cloud_only` (the browser ignores it in the registry), and when a deprecated Chromium policy is planned by a feature that plans none of its `replaced_by` policies (known cases are listed in `DEPRECATED_WITHOUT_REPLACEMENT` in `tools/inventory.py` and shown as warnings). It also errors when a value planned for Edge does not fit the type or range the Edge ADMX gives, and when an Edge policy exists only at the Recommended level (Browser Forge writes Mandatory).

## Edge policy templates

`msedge.admx` is the file `windows/admx/msedge.admx` from Microsoft's *Microsoft Edge Policy Templates*, kept byte for byte (UTF-16). The ADML language files are not kept, so the CSV has no captions.

| | |
|---|---|
| Version | Microsoft Edge 158.0.4370.33 (stable) |
| Downloaded | 2026-11-24 |
| Page | https://www.microsoft.com/en-us/edge/business/download (Edge for Business, "Get policy files") |
| File | https://msedge.sf.dl.delivery.mp.microsoft.com/filestreamingservice/files/fc2a8af4-aaf3-44f6-9ab3-0434bfef37d1/MicrosoftEdgePolicyTemplates.cab |

The `.cab` holds a zip with `windows/admx/msedge.admx`. The page lists the current link per version in its embedded data (`policyUrl`); `https://aka.ms/edgepolicytemplates` redirects to Bing and cannot be fetched by a script.

An ADMX defines a policy only if it works on Windows, so a policy in Microsoft's web reference that is mobile-only or macOS-only (for example `EdgeCopilotEnabled`, `NTPContentSuggestionsEnabled`) is not in `edge-policies.csv`, and `check` rejects it. A policy that can also be set as Recommended has a second `X_recommended` entry under the `Recommended` subkey; the CSV folds the two into one row (`levels`). `deprecated` is not in the ADMX and is carried over from the previous CSV; `obsolete` comes from the ADMX (`supportedOn` starts with `OBSOLETE_`).

To refresh: download the current templates as above, replace `research/msedge.admx`, run `python3 tools/inventory.py edge-admx` and then `check`.
