# Architecture

Browser Forge configures existing browsers through the mechanisms their vendors already support (enterprise policies, `user.js` prefs, macOS defaults). It never patches binaries, never forks a browser and never disables updates.

## Goals

- **One tool, many browsers.** A feature such as "disable AI assistants" is defined once and translated to Chrome, Edge, Brave, Firefox and its forks.
- **Reversible.** Every change is backed up and can be reverted per feature, per browser or completely.
- **Transparent.** Before anything is written the user sees the exact diff (policy names, values, files). Everything can also be exported as `.reg`, `.json`, `user.js` or `.mobileconfig` without applying.
- **User stays in control.** Settings are applied as *recommended* (user can change them) wherever the browser supports it; *mandatory* only where it is the only option.
- **Safe by construction.** A hard-coded safety list (`catalog/safety.yaml`) blocks anything that disables updates, weakens TLS or punches holes into Safe Browsing. CI fails if a feature violates it.

## Non-goals

- Forking or rebuilding browsers (LibreWolf, ungoogled-chromium already exist).
- Changing Tor Browser / Mullvad Browser (any change weakens their anonymity).
- Mobile browsers (no system-level configuration without MDM / root).
- Managing fleets of PCs. Enterprise admins have GPO / Intune; this is for individuals.

## Overview

```
 ┌──────────────┐   ┌──────────────┐   ┌──────────────────────────────┐
 │   catalog/   │──▶│   Planner    │──▶│ Adapters                     │
 │  YAML data   │   │ preset +     │   │  chromium-policy  (win/lin/mac)
 │  features    │   │ selection →  │   │  chromium-prefs   (v2)       │
 │  browsers    │   │ ChangeSet    │   │  gecko            (policies.json + user.js)
 │  presets     │   │ per browser  │   │  safari-defaults              │
 │  safety      │   └──────┬───────┘   └──────────────┬───────────────┘
 └──────────────┘          │                          │
        ▲                  ▼                          ▼
 ┌──────┴───────┐   ┌──────────────┐          ┌──────────────┐
 │  Detection   │   │  Diff / UI   │          │ State store  │
 │ installed    │   │ GUI + CLI    │          │ backups,     │
 │ browsers     │   └──────────────┘          │ ownership    │
 └──────────────┘                             └──────────────┘
```

### 1. Catalog (data, no code)

All knowledge lives in YAML so that adding a setting never needs a code change.

| File | Content |
|---|---|
| `catalog/browsers.yaml` | Browser id, engine, adapter, `inherits`, `capabilities`, policy store / profile paths per OS, process names |
| `catalog/features/*.yaml` | Features grouped by category |
| `catalog/presets.yaml` | Cumulative presets (`minimal` → `balanced` → `privacy` → `paranoid` → `hardened` → `fortress`) and add-on sets |
| `catalog/extensions.yaml` | Extension IDs per store (Chrome Web Store, Edge Add-ons, AMO) |
| `catalog/safety.yaml` | Forbidden policies, patterns, prefs and command-line switches |
| `research/*.csv` | Raw inventories of every upstream policy / pref (see [RESEARCH.md](RESEARCH.md)); `tools/inventory.py check` validates catalog names against them |

**Feature schema**

```yaml
- id: ai.assistant                 # unique, <category>.<name>
  title: Disable built-in AI assistants
  description: ...
  risk: safe | changes-behavior | may-break
  notes: [...]                     # shown as warnings in the UI
  conflicts_with: [other.id]       # must be symmetric
  supersedes: [other.id]           # if both are selected, this one wins on shared settings
  params: [...]                    # user choices, e.g. DoH provider, search engine
  skip_for: [brave]                # browsers where the feature makes no sense
  extensions: [ublock-origin]      # alternative to `apply` for extension installs
  apply:
    chromium:                      # block key = an entry in a browser's `inherits`
      policies: { Name: value }
    chrome:   { policies: {...} }  # browser-specific overlay
    edge:     { policies: {...} }
    gecko:
      policies: { DisableTelemetry: true }
      prefs:    { toolkit.telemetry.enabled: false }
    safari:   { defaults: {...} }
    ungoogled: { flags: { popups-to-tabs: true } }      # chrome://flags in Local State
    firefox:
      shortcut: { icon: "{icon}", args: [...] }       # launcher icon / name / switches
      userchrome: { snippets: [...] }                  # userChrome.css snippets
```

**Parameter templates.** Values may reference parameters: `"{param}"`, a field of a choice
`"{param.field}"` (choices can be maps with per-browser values), and simple filters such as
`"{languages|join(',')}"`. A value that resolves to `null` is **not written** (and removed if an earlier apply of the same
feature wrote it) – that is how a choice says "leave this browser alone" (e.g. Chromium has no
"bookmarks bar on new tab only", Smoothfox profiles use different pref subsets).

**Policies a browser does not have.** A shared block (`chromium`) applies to Chrome, Edge, Brave and
Chromium, but vendors differ. A policy the shared block names and one browser lacks is cancelled
in that browser's own block with a literal `null`:

```yaml
edge:
  policies:
    PromotionsEnabled: ~      # Edge does not have this policy
```

The planner drops it and reports it as "not available in this browser". `null` is only allowed in
browser-specific blocks, never in `chromium` / `gecko`. A feature that has nothing left for a browser
gets `skip_for: [browser]`. `tools/inventory.py check` turns a missing cancellation into an **error**
(a shared policy Edge does not have, and the feature neither nulls nor skips), and also rejects a
`null` for a policy the browser does have; `crates/planner/tests/inventory.rs` checks the same on
the real plans of every preset against `research/*-policies.csv`.

`verify: "..."` is a reserved key allowed at block or mechanism level. It marks research that is still open; the planner ignores it and `docs/VERIFY.md` lists it.

**Inheritance.** Each browser lists the blocks it consumes, e.g. Brave `inherits: [chromium, brave]`, LibreWolf `inherits: [gecko, librewolf]`. The planner merges them in order. Policy objects (e.g. Firefox `GenerativeAI`, `FirefoxHome`, `AIControls`) are **deep-merged** across features, so several features can each set part of one policy.

**Capabilities.** A browser declares what can be written (`policies`, `prefs`, `overrides_cfg`, `prefs_file`, `defaults`, `shortcut`, `flags`, `userchrome`). Parts of a feature that need a missing capability are dropped and shown as "not supported on this browser". For LibreWolf, `prefs` blocks are written into `librewolf.overrides.cfg` instead of `user.js`.

### 2. Detection

Finds installed browsers, versions and profiles.

| OS | Method |
|---|---|
| Windows | `HKLM/HKCU\...\Uninstall` keys, `App Paths`, known install dirs, `profiles.ini` for Gecko |
| Linux | binaries in `PATH`, `/opt`, `/usr/lib*`; Flatpak (`flatpak list --app`) and Snap (`snap list`) |
| macOS | `/Applications/*.app` + `Info.plist` bundle id and version |

Version matters: the planner drops policies the installed version does not know (e.g. Firefox ESR and `GenerativeAI`) and reports them as "needs newer version".

### 3. Planner

Pure function, no I/O → easy to unit-test.

```
plan(selection, detected_browsers, catalog) -> Vec<ChangeSet>
```

1. Expand the preset (`extends` chain + globs) and apply the user's manual toggles.
2. Resolve `params` (DoH provider, search engine…).
3. Reject conflicts (`conflicts_with`) with a clear message.
4. For each detected browser: merge `apply` blocks along `inherits`, deep-merge policy objects, drop unsupported capabilities, skip `skip_for`.
5. Run the safety filter (same rules as CI) as a second line of defence.
6. Compare with the current state → a `ChangeSet` of `add / change / remove` operations, plus "already set" items (e.g. LibreWolf already has telemetry off).

### 4. Adapters

Each adapter knows how to read current state, write a `ChangeSet`, and restore a backup.

#### `chromium-policy` – Chrome, Edge, Brave, Chromium, Vivaldi

| OS | Where | Notes |
|---|---|---|
| Windows | `HKLM\SOFTWARE\Policies\<vendor>` (machine) or `HKCU\...` (user, no admin) | Values: DWORD for bool/int, REG_SZ for strings, sub-keys `1,2,3…` for lists, JSON string for dict policies. `...\Recommended` sub-key for recommended level |
| Linux | `/etc/opt/<browser>/policies/managed/browser-forge.json` and `.../recommended/` | Own file name so we never touch other admins' files. Needs root |
| macOS | `.mobileconfig` profile per bundle id | macOS no longer allows silent profile install → open System Settings and guide the user |

Recommended vs. mandatory: the policy templates (Chrome `policy_templates.zip`, Edge, Brave) say per policy whether the recommended level is supported. That metadata is generated into the catalog build (see *Catalog maintenance*).

#### `chromium-prefs` – Opera, Opera GX (deferred to v2, experimental)

Opera ignores enterprise policies, so the only option is editing the profile's `Preferences` JSON (and possibly `Local State`).

- The browser **must be closed** – the tool checks the process list and refuses otherwise.
- Writes via temp file + atomic rename; keeps a copy of the original.
- Chromium protects some prefs with MACs in `Secure Preferences`; such prefs are reset by the browser if edited. Every key must be tested and marked as working per Opera version.

#### `gecko` – Firefox and forks

Two layers:

1. **`policies.json`** in `<install dir>/distribution/` (Windows, macOS app bundle, Linux install dir) or `/etc/firefox/policies/` (Linux). The adapter **merges** into an existing file and records the value each policy had before. On Windows the registry (`HKCU`, then `HKLM`, under `SOFTWARE\Policies\<vendor>\<application name>`) is read **in addition** to `policies.json`, not instead of it: see *Registry and `policies.json`* below.
2. **`user.js`** in each selected profile, inside a marked block:

```js
// BEGIN browser-forge
user_pref("toolkit.telemetry.enabled", false);
// END browser-forge
```

Important for revert: removing a line from `user.js` does **not** reset the pref – Firefox already copied it to `prefs.js`. Revert therefore writes the original value back (or removes the line from `prefs.js` while Firefox is closed). The original values are read from `prefs.js` before the first apply.

LibreWolf: prefs go to `librewolf.overrides.cfg` (same marker approach).

**Registry and `policies.json`** (read from the code of Waterfox 153.7.0 and Firefox 160, `EnterprisePoliciesParent` / `WindowsGPOParser` in `omni.ja`; not tested by running them):

- Both sources are used. They are merged **per top-level policy** and the registry wins: a policy the registry sets replaces the same policy from `policies.json` as a whole (no merging inside it). Policies only in `policies.json` still apply. `HKLM` overrides `HKCU`.
- The key is `<vendor>\<application name>`, the name being `Name=` in `application.ini`. Firefox reads only `Mozilla\Firefox`; Waterfox reads `Mozilla\Waterfox` **and** `BrowserWorks\Waterfox` (catalog field `registry_vendors`).
- A registry source without any value (e.g. `Mozilla\Firefox` with only an empty `Certificates` sub-key) is ignored. As soon as it has any value, even `""`, every top-level name in it counts, empty ones included.
- So the planner marks a policy that the registry sets as a **conflict** (`KeepExisting`): it is shown in the plan and not written to `policies.json`, where it would have no effect. A registry value equal to the planned one is simply "already set".

**Writing (Waterfox, Floorp, Zen; Firefox and Developer Edition behind a flag).** The registry key of each is `Mozilla\<Name>` (checked in the code of Floorp 12.21, Zen 1.24.3b, Firefox 160 and Developer Edition 161); Waterfox alone also reads `BrowserWorks\<Name>`. Firefox and Developer Edition share `Mozilla\Firefox`. `adapters::apply::gecko`:

- `policies.json`: the plan's merged value per top-level policy is written into `<install dir>\distribution\policies.json`. The original file is copied verbatim next to `state.json` first, `state.json` records the previous value of every policy, and revert puts back only those values. An existing file is merged, never replaced; its formatting is normalised on the way (the verbatim original is the backup). A file or the `distribution` directory that Browser Forge created is removed again only if it is empty.
- `user.js`: only the block between `// BEGIN browser-forge` and `// END browser-forge` of the profile detection chose (for Waterfox the default one) is written, with the line ending of the file. `user.js` and `prefs.js` are copied first. The state records the separator that was added so that revert gives back the original bytes. **Refused while the browser runs** (checked read-only through `detect`, before anything is read), for `apply` and for the revert of `user.js`.
- **`prefs.js` is restored too.** The browser copies the prefs of `user.js` into `prefs.js` when it starts, so removing the block alone would leave them set. At apply time (browser closed) the state records, for every pref of the block, its value in `prefs.js` or "not set", and the name of the `prefs.js` backup. At revert, after the block is removed, a pref that still has the value Browser Forge wrote goes back to the recorded value (its line is removed if it had none); one that has another value now was changed by the user and is left, with a warning. If `prefs.js` did not exist at apply time, or its backup is gone, `prefs.js` is not touched (the second case with a warning).
- `state.json` becomes version 2 only when it holds a file record or a JSON value; version-1 files load unchanged.

#### `shortcut` – launcher icon, name, switches (all except Safari)

Not a browser setting but a tool feature: custom icon, custom name, per-profile launchers and
command-line switches (e.g. `--no-pings`, `--force-device-scale-factor`).

| OS | What is changed |
|---|---|
| Windows | `.lnk` files we create or that the installer created (Desktop, Start menu, taskbar pins): `IconLocation`, name, `Arguments`. The browser `.exe` is never modified. |
| Linux | A user-level copy of the `.desktop` file in `~/.local/share/applications` (`Icon=`, `Name=`, `Exec=` switches). |
| macOS | Custom icon on the `.app` bundle (`NSWorkspace.setIcon`). Browser updates reset it → re-applied on the next run. Switches are not supported on macOS. |

Switches are checked against `forbidden_switches` in `safety.yaml` (no `--no-sandbox`, `--disable-web-security`, …).

**Windows implementation** (crate `shortcut` for the file format, `detect` for finding, `planner::shortcuts`, `adapters::apply::shortcut`):

- *Finding.* Shortcuts are looked for on the user's desktop (the Known Folder, so a OneDrive-redirected one too), `Public\Desktop`, the Start menu (user and all users, plus one sub-folder named like the browser), the taskbar pins (`...\User Pinned\TaskBar`) and our own `Browser Forge` folder. Only a shortcut whose **target is the browser's own executable** counts: the "Private Browsing" launchers, uninstallers, Chrome apps (`--app-id`) and MSIX installs are never touched.
- *What changes.* The icon location (and the copy of it in the icon-environment block), the description (the tooltip; "name"), and for a new launcher its arguments. An existing shortcut is **never renamed** (its file name is what Start, search and pins refer to). A **pinned** shortcut gets the icon only. The AppUserModelID, the target, the item-ID list, the working directory and every other byte stay, which the writer checks on the result; `Taskband` in the registry and the icon cache are not touched, and Explorer is not restarted.
- *Launchers* (`app.profile-launchers`) are copies of the browser's own Start menu shortcut, created in `Start Menu\Programs\Browser Forge` with the profile arguments (`--profile-directory="Profile 1"` for Chromium, `-P "name" --no-remote` for Gecko), checked against `forbidden_switches`. They keep the AppUserModelID of the shortcut they were copied from.
- *Icons.* Only a file the user gives (`--param app.custom-icon.icon=FILE`): an `.ico` (structure checked: header, directory, every image inside the file, PNG or BMP data, at most 2 MiB) or a square `.png` of 16 to 256 pixels, which is wrapped into an `.ico`. A missing 16/32/48/256 size is a warning. The file is copied to `%LOCALAPPDATA%\browser-forge\icons\<hash>.ico`, outside every browser folder. Built-in sets are not available yet and are reported as such.
- *OneDrive.* A shortcut in a OneDrive folder would point to an icon file that exists on this PC only, so it is skipped with a warning unless `--allow-synced-folders` is given.
- *State and revert.* The original of every changed shortcut is copied verbatim next to `state.json` and also kept in the state (hex, with its SHA-256) before the first change. Revert puts the original bytes back **only if the shortcut still is what Browser Forge wrote** (its hash); a shortcut edited since is left and reported. A launcher is deleted if it is still as created, then the `Browser Forge` folder and the icon file nothing refers to any more.
- *Commands.* `plan --enable app.custom-icon --param app.custom-icon.icon=FILE --shortcuts-only --dry-run` lists exactly the files that would change; `apply` with the same options writes them (`--shortcuts-only` leaves policies and preferences of the preset alone). Chrome, Firefox and Firefox Developer Edition need their confirmation flags as for everything else; a machine-wide shortcut needs an administrator.

#### `prefs_file` – Chromium `Preferences` (browser closed)

Chromium protects a fixed list of prefs with an HMAC in `Secure Preferences` and resets them if
they are edited from outside (`kTrackedPrefs` in `chrome/browser/prefs/chrome_pref_service_factory.cc`).
On Windows and macOS that list is enforced: home page, home button, startup action and URLs,
pinned tabs, default search provider, extensions, extension developer mode, signed-in account and
a few internal ones. **Those settings must only be written as policies.** Everything else (theme
colour scheme, vertical tabs, hover cards, accept-languages, Brave NTP prefs…) is a plain pref and
can be written into `Preferences` while the browser is closed.

**Implementation** (`planner::chromium_prefs`, `adapters::apply::prefs_file`):

- *Keys* are dotted paths into the JSON (`edge.vertical_tabs.opened`). The planner plans them per
  profile (`--profile`, `--all-profiles`, default: the default profile) against the profile's
  `Preferences`; a profile without that file, or with a file that is not a JSON object, is reported
  and skipped, never created.
- *Protected keys* are refused in two layers: the planner mirrors `kTrackedPrefs` (and everything
  below or above those keys, plus `protection`, `extensions`, `google.services`, `sync`, ...); the
  writer also reads the profile's own `Secure Preferences` and `protection.macs`, so a key that Edge
  or Brave track on top of that is refused too. `Secure Preferences` is never written.
- *Writing.* Only while the browser is closed (checked before anything is read or written, also for
  revert). The file is checked to read back as the same data, copied verbatim next to `state.json`,
  the state (one record per key: before, after, parents created) is written first, then the file,
  compact like Chromium writes it. A key that changed since the plan stops the apply.
- *Revert* restores **one key at a time**: if it still has the value we wrote it is put back (or
  removed together with the parents we created); a value the browser changed since is left and
  reported. Nothing else in the file is touched: Chromium rewrites the file on every run, so no
  whole-file hash is used.
- *State* version 3 is written only when such a record exists, so an older build refuses the file
  instead of reverting these records as something else.
- Real `Preferences` files of Edge, Brave and Chromium were read and written back in a test
  (`BROWSER_FORGE_PREFS_FILES`): the data are identical; Brave and Chromium byte for byte.

#### `flags` – chrome://flags (Chromium family)

Writes the list `browser.enabled_labs_experiments` in `Local State` (browser closed). Entry format,
from `about_flags.cc`:

| Flag type | Catalog value | Stored as |
|---|---|---|
| single value (`SINGLE_VALUE_TYPE`) | `true` | `name` |
| feature (`FEATURE_VALUE_TYPE`, `ENABLE_DISABLE_VALUE_TYPE`) | `true` / `false` | `name@1` / `name@2` |
| multi value / variations | choice string, e.g. `never` | `name@<index>` into the choice list |

`research/chromium-flags.csv` and `research/ungoogled-flags.csv` hold every flag with its type and
choice order; `inventory.py check` rejects unknown flags and unknown choice values.

#### `userchrome` – Firefox CSS

Appends snippets to `chrome/userChrome.css` inside the same BEGIN/END marker block as `user.js`
and sets `toolkit.legacyUserProfileCustomizations.stylesheets`. Snippets are small and tested
against each Firefox release.

#### `safari-defaults` (phase 3)

`defaults write com.apple.Safari <key> <value>` inside the sandbox container. Requires Full Disk Access for the app; otherwise generate a `.mobileconfig`.

### 5. State store and revert

```
Windows: %ProgramData%\Browser Forge\state.json   (machine) / %LOCALAPPDATA%\Browser Forge (user)
Linux:   /var/lib/browser-forge/state.json         / ~/.local/state/browser-forge
macOS:   /Library/Application Support/Browser Forge / ~/Library/Application Support/Browser Forge
```

For every write the state records: browser, adapter, location, key, **previous value (or "absent")**, new value, feature id, timestamp, tool version. This gives:

- revert one feature, one browser, or everything;
- detection of drift (browser update or user changed the value);
- never removing policies we did not create.

### 6. Front-ends

- **CLI** – scriptable, also used by the one-line installer.

  ```
  browser-forge list                      # installed browsers, profiles, presets (alias: detect)
  browser-forge validate                  # catalog rules, same as tools/catalog.py
  browser-forge plan  --preset balanced [--browser edge] [--enable ai.assistant] [--disable ext.adblock]
  browser-forge apply --preset balanced --yes
  browser-forge revert [--feature ...] [--browser ...] [--all]
  browser-forge export --preset privacy --format reg|json|userjs|mobileconfig --out ./out
  ```

- **GUI** – WinUtil-style tabs: *Browsers* (detected, status) · *Tweaks* (features grouped by category, risk badge, per-browser support icons) · *Extensions* · *Search & DNS* · *Presets* · *Revert / History*. Every apply shows a diff dialog first.

## Tech stack (proposal)

| Part | Choice | Why |
|---|---|---|
| Core, adapters, CLI | **Rust** | Single static binary for Windows / Linux / macOS, no runtime; good registry (`winreg`), plist and JSON crates. chrome-debloat proves the approach |
| GUI | **Tauri 2** + TypeScript (Svelte or React) | Small binary, uses system WebView; front-end is regular web development |
| Catalog | YAML embedded at build time (`include_str!`) | No remote code/config at runtime; updates ship as signed releases |
| Dev tooling | Python (`tools/catalog.py`) | Validation and doc generation; can be ported to a Rust `xtask` later |

Workspace layout (planned):

```
crates/
  catalog/     serde models, loading, validation (same rules as tools/catalog.py), safety rules
  detect/      installed browsers, versions, profiles, existing policies (read-only System trait)
  planner/     preset expansion, merge, conflicts, safety, diff (pure)
  adapters/    chromium-policy (registry entries, .reg), gecko (policies.json, user.js); planned:
               chromium_prefs.rs, safari.rs, Linux / macOS variants
  cli/         `browser-forge` binary: list, validate, plan --dry-run
  state/       state.json model: what was written, before / after values, revert selection (pure data)
apps/
  gui/         Tauri app (Phase 2)
catalog/       YAML (this repo, already here)
tools/         catalog.py
```

### Current implementation (Phase 1 skeleton)

Read-only commands: `browser-forge list`, `validate`, `history` and `plan --preset P [--browser ID]
--dry-run` (a `plan` without `--dry-run` is refused). `detect::System` has no write method.

**The one write path** is `adapters::apply` (`crates/adapters/src/apply/`), used by
`browser-forge apply --preset P --browser <id>` and `browser-forge revert`. It is deliberately
narrow:

- only `chromium`, `edge`, `brave`, `chrome`, `waterfox`, `floorp`, `zen`, `firefox` and `firefox-dev` (one
  allow-list line, `WRITABLE_BROWSERS`); Nightly, ESR, LibreWolf, ungoogled-chromium and every other
  id are refused with "not supported yet" before anything is read or shown;
- **`firefox` and `firefox-dev`** additionally need `--i-know-firefox-is-my-daily-browser` to `apply`
  (like Chrome; `revert` does not). Both run as `firefox.exe`, so either one running blocks `user.js`
  changes for both; Their policy keys come from the catalog;
- **Chrome** additionally needs `--i-know-chrome-is-my-daily-browser` to `apply` (refused before
  the plan is even shown). `revert` never needs it: it only puts back what Browser Forge wrote;
- only `HKLM`, mandatory level, and only as an elevated administrator (checked first, with a clear
  error otherwise);
- `apply` shows the plan, then needs `--yes` or an interactive "yes"; without a terminal and
  without `--yes` it refuses;
- before the first write the affected keys are exported to `backup-<time>-chromium.reg` next to
  `state.json` (`%LOCALAPPDATA%\browser-forge`), then every value is recorded in `state.json`
  (before, after, time, feature ids, keys created) *before* the registry is touched;
- an existing value is never overwritten without that record; a value that appeared after the plan,
  or one of a type we do not handle, aborts with nothing written;
- `revert --feature F | --browser B | --all` restores the recorded `before` values from
  `state.json` (not from the backup), skips values somebody changed since, leaves settings shared
  with an unselected feature alone, and deletes a key only if Browser Forge created it and it is
  empty again.

`crates/cli/tests/no_writes.rs` fails the build if write-capable code (registry or file writes,
starting a process) appears anywhere except `crates/adapters/src/apply/` (plus the catalog build
script, which writes only to cargo's `OUT_DIR`), and if that module learns about any browser
beyond its one allow-list line and the Chrome gate.

Merging with policies that already exist (Chromium family):

- Chromium precedence is `HKLM` over `HKCU` and *mandatory* over *recommended*.
- A **different** value in the **same** key, hive and level wins over ours (we never overwrite
  what we did not write) and is reported as the warning *"existing value won"*.
- The same policy set elsewhere (other hive or level) is only an *info* line, saying which value
  is effective under the precedence above.
- Dictionary policies (JSON text in the registry) and lists (sub-keys `1`, `2`, …) are compared as
  JSON and merged: missing keys / items are added, existing leaf values win.
- `policies.json` and `user.js` follow the same rule; `user.js` values outside the Browser Forge
  block count as the user's own.

Known gaps (tracked in the roadmap): policies are written at the mandatory level only (the
recommended-level support metadata is still missing), no version filtering, extension installs and
the `prefs_file` / `flags` / `shortcut` / `userchrome` / `overrides_cfg` mechanisms are not planned
yet, Firefox `[Install…]` default-profile sections are ignored, ESR is told apart from release
Firefox by its registry name only, and ungoogled-chromium is not distinguished from Chromium.

`catalog` is stricter than `tools/catalog.py` in three places: unknown YAML fields and duplicate
keys fail loading, and a malformed shape never panics.


Alternative if Rust is too much at first: PowerShell + WPF exactly like WinUtil (Windows only), then port. Not recommended because Linux/macOS would mean a rewrite.

## Distribution

- GitHub Releases with SHA-256 checksums; code signing later (Windows SmartScreen warns on unsigned binaries).
- One-liners like WinUtil:
  ```powershell
  irm https://<domain>/win | iex          # downloads release, verifies checksum, starts GUI
  ```
  ```sh
  curl -fsSL https://<domain>/install.sh | sh
  ```
- Elevation: machine-wide changes need admin/root (UAC prompt / `sudo`). A "current user only" mode writes `HKCU` policies on Windows and avoids admin where the browser supports it.

## Known limitations in v1.1.0

- **Firefox new tab wallpaper.** Only switching the wallpaper feature off is offered (`newtabWallpapers.enabled`). Choosing a particular wallpaper is not: the built-in wallpapers come from a remote service, and no verified source lists their identifiers.
- **Firefox compact density.** `look.compact-ui` sets `browser.compactmode.show` and `browser.uidensity = 1`. Neither has been confirmed on a real install or against a verified upstream source, so treat it as experimental. Chromium and Edge have no compact density setting.
- **Edge new tab page.** `look.newtab-background` and `look.newtab-top-sites` write the policies (verified by HKLM read-back and `check`), but the visual effect was not confirmed on the test profile.
- **IceCat.** It is in the catalog with Linux paths only. Nothing is written on Windows, and it has not been tested. GNU has no official Windows build; the winget package `Icecat.Icecat` is a third-party build (icecatbrowser.org) and was not installed.
- **Safari.** Not implemented (Phase 3). It needs a Mac, Full Disk Access for `defaults`, and has no public key list.
- **Vivaldi.** Only policies are written, to its own key `Software/Policies/Vivaldi`. Vivaldi implements only part of the Chromium policies, so a policy can be set and shown as OK on its policy page yet have no visible effect.
- **LibreWolf.** Policies are merged into its own `policies.json` (a LibreWolf update replaces that file) and prefs go to the profile's `user.js`. `librewolf.overrides.cfg` is not written, and LibreWolf's own `librewolf.cfg` may still set or lock a pref.
- **Firefox telemetry identifiers.** When `DisableTelemetry` takes effect while Firefox (or a fork) runs, Firefox discards its own telemetry identifiers in `prefs.js`: `datareporting.dau.cachedUsageProfileID` and `cachedUsageProfileGroupID` become placeholder values, and `toolkit.telemetry.user_characteristics_ping.uuid` is removed. Browser Forge never wrote them, so a revert does not restore them; Firefox creates new ones if telemetry is enabled again.
- **Experimental browsers.** Firefox ESR, Nightly, ungoogled-chromium and IceCat have not been run on a real machine and are not written; see the README table.
- **Extensions installed by policy.** `ext.*` features force-install the extension (`ExtensionInstallForcelist`, Gecko `ExtensionSettings`). It cannot be removed in the browser until the feature is reverted; the plan and the window warn about it.
- **chrome://flags.** Written to `browser.enabled_labs_experiments` in `Local State` while the browser is closed. The choice numbers were checked on Edge 158 and Brave 1.100; Chrome was not run for them. A choice number can change between Chromium versions.
- **ungoogled-chromium flags with a text choice** (`bookmark-bar-ntp`, `custom-ntp`, `close-confirmation`, `close-window-with-last-tab`, `scroll-tabs`, `show-avatar-button`, `tab-hover-cards`) are not written: their choice numbers could not be checked (no official Windows build).
- **Launch switches.** `privacy.hyperlink-pings`, `look.ui-scale` and `look.reduced-motion` exist in Chromium browsers only as command-line switches; they are unavailable there (a switch would reach only the per-profile launchers).
- **userChrome.css.** The block is written and reverted by tests; it was not yet checked in a running Firefox.
- **`browser-forge-gui --version`** prints to standard output, which a GUI program has only when the output is piped or redirected (`cmd /c "browser-forge-gui --version | more"`, or `| Write-Output` in PowerShell); run directly in PowerShell, the line appears after the prompt. The version is also in the window title and in the file's properties.
- **Reverting a whole browser changed.** `revert --browser X` or `revert --all` without `--feature` undoes every apply ever made, not just the last one. Interactively it asks you to type the browser id (or `all`); with `--yes` it also needs `--i-know-this-reverts-everything`, otherwise nothing is changed. The `Undo:` line printed after `apply` now uses `--feature`, so it undoes only that apply. Scripts that called `revert --browser X --yes` must add the flag or switch to `--feature`.

## Known limitations and risks

- **"Managed by your organization".** Chromium browsers show this once any policy is set. Explain it in the UI before the first apply; `NTPFooterManagementNoticeEnabled=false` hides only the new-tab footer.
- **Unmanaged Windows.** Chrome and Edge ignore some policies (e.g. default search, startup URLs, homepage, extensions from outside the store) on Windows PCs that are not domain-joined, Intune-enrolled or cloud-managed. Each such policy must be tested on Windows 11 Home and marked in the catalog.
- **Policy churn.** Vendors add, rename and remove policies every release (especially AI ones). See below.
- **Opera** (deferred to v2) has no policy support; the prefs-file approach may break with any update.
- **Flatpak / Snap** browsers read policies from different locations (sandbox). Phase 2.
- **macOS profiles** cannot be installed silently; user interaction is always required.

## Catalog maintenance

A scheduled CI job (weekly):

1. Downloads the latest policy templates: Chrome `policy_templates.zip`, Edge policy docs, Brave templates, `mozilla/policy-templates`.
2. Flags every catalog policy that is **deprecated or removed**, and lists **new** policies matching keywords (`AI`, `Gemini`, `Copilot`, `GenAI`, `Shopping`, `Promotion`, `Telemetry`…) as candidates.
3. Regenerates recommended-level support metadata.
4. Opens an issue with the diff.

For Firefox prefs, diff against Betterfox / arkenfox on each Firefox major release.

## Testing

- **Unit tests:** planner (preset expansion, merge, conflicts, safety) with fixture catalogs.
- **Golden files:** generated `.reg`, `policies.json`, `user.js`, `.mobileconfig` compared to checked-in snapshots.
- **Integration (CI):** GitHub Actions `windows-latest`, `ubuntu-latest`, `macos-latest` – install browsers, apply, then read back `chrome://policy` via the DevTools protocol (headless) and `about:policies` via Marionette / remote protocol; revert and check the original state is restored.
- **Manual matrix** before release: Windows 11 Home + Pro, Ubuntu, Fedora, macOS.

## Prior art

| Project | What we learn |
|---|---|
| [Just the Browser](https://github.com/corbindavenport/just-the-browser) (MIT) | Minimal policy sets for Chrome, Edge, Brave, Firefox; `.reg`, `.mobileconfig`, `policies.json` formats |
| [chrome-debloat](https://github.com/yashgorana/chrome-debloat) (Apache-2.0) | Rust TUI, policy groups and presets, Windows/Linux/macOS policy locations, revert |
| [Betterfox](https://github.com/yokoffing/Betterfox) (MIT) | Curated Firefox `user.js`, Zen and Waterfox variants |
| [arkenfox user.js](https://github.com/arkenfox/user.js) | Hardened Firefox reference (too strict for defaults) |
| [BraveDebloater](https://github.com/osfv/BraveDebloater) | Brave-specific policies, safety blocklist idea |
| [WinUtil](https://github.com/ChrisTitusTech/winutil) | UX model: tabs, presets, one-line install |

Policy and pref names are facts from vendor documentation; no code is copied from these projects.
