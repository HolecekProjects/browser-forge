# Changelog

Browser Forge was called browserutil up to 1.0.0.

## 1.1.2 - 2026-12-03

### Changed
- **The launcher tries a failed download again.** A download of `SHA256SUMS` or of the zip that breaks off (for example "connection reset", os error 10054) is tried twice more, 2 s apart, before the installed version is started. A wrong checksum, a damaged zip and the check for the latest release are not repeated.
- **`launcher.log` records the checksum:** a line `SHA-256 verified <hash>` is written once the zip matches `SHA256SUMS`, before anything is switched, and each repeated try gets a line of its own.

## 1.1.1 - 2026-12-03

### Changed
- **SECURITY.md** no longer says "no network access". The programs themselves use no network; the launcher contacts `api.github.com` on every start to look for a newer release (see [Automatic updates](README.md#automatic-updates)). To run without any network access, start `browser-forge-gui.exe` directly.
- **LICENSE** lists the material the MIT license does not cover: the Edge policy templates (`research/msedge.admx`, Microsoft), the fonts Inter (OFL) and Phosphor (MIT), and the names and logos of browsers (trademarks of their owners).
- **README:** the link to the known limitations pointed to a heading that no longer exists. It works again.
- Leftovers of the old name and internal labels (`task 00xx`, issue numbers) removed from comments, the catalog and the research notes. The old name stays only where the compatibility with browserutil needs it.

## 1.1.0 - 2026-12-03

### Renamed: browserutil is now Browser Forge
- The name shown everywhere is **Browser Forge**; the programs are `browser-forge.exe`, `browser-forge-gui.exe` and `browser-forge-launcher.exe`, the release zip `browser-forge-X.Y.Z-windows-x64.zip`, the repository `HolecekProjects/browser-forge` (GitHub redirects the old address). Entries below 1.1.0 keep the old name.
- **What browserutil wrote stays revertable:** the first time Browser Forge runs it copies the state and backups from `%LOCALAPPDATA%\browserutil` to `%LOCALAPPDATA%\browser-forge` (the old folder is kept). `revert` and `check` recognise the old `user.js` and `userChrome.css` markers (`// BEGIN browserutil` ... `// END browserutil`) and the records of the old `state.json`; the next write replaces the old markers with `// BEGIN browser-forge` ... `// END browser-forge`. Profile launchers made before stay in the `Browserutil` Start menu folder and are still found; new ones go to `Browser Forge`.
- **`install.ps1`** removes the old browserutil installation (its programs in `%LOCALAPPDATA%\Programs\browserutil`, its `browserutil` shortcuts, its PATH entry, which the new folder replaces) and installs Browser Forge.

### Added
- **Launcher with automatic updates:** `browser-forge-launcher.exe` (no window, the app's icon). It asks GitHub for the latest release (3 s), and when it is newer than the installed one downloads the zip and `SHA256SUMS` of that release (HTTPS, this repository only), checks the SHA-256, unpacks it into a new folder next to the installation and only then switches the files; the previous ones stay as `*.old`. Offline, at the API limit or on any error it changes nothing. Then it starts `browser-forge-gui.exe` as administrator and ends; it never starts anything else. Log: `%LOCALAPPDATA%\browser-forge\launcher.log`.
- Tests for the update step: version comparison, the checksum, a failed download (the old version stays), a damaged zip or unsafe paths in it (nothing is switched), undoing a half-done switch.

### Changed
- **`install.ps1`** installs the launcher too; the **Browser Forge** shortcuts in the Start menu and (new) on the desktop start it, with its icon. `-NoDesktopShortcut` leaves the desktop one out; `-Uninstall` removes the launcher and the shortcuts that point into the installation.
- The release zip contains `browser-forge-launcher.exe`.

## 1.0.0 - 2026-12-03

The first stable release: the window, the command line, the catalog of features and the verified support for eleven browsers are complete.

### Changed
- **New icon:** a browser window with setting sliders on the accent blue, in place of the plain ring. The executable, the taskbar, the Start menu and the open window all show the same picture. The small sizes (16 to 32 px) are drawn simpler so they stay readable, and the `.ico` now has 24 px too (the taskbar at 150 % scaling).
- **The window icon** is read from the same `.ico` that is built into the executable, so the two can no longer differ.
- **README screenshots** show the new icon and version 1.0.0.

### Added
- `tools/make-icon.py` draws the icon, so it can be made again from the source.

## 0.4.4 - 2026-12-03

### Added
- **Icon of the program:** `browserutil-gui.exe` carries its icon, so Explorer, the Start menu and the taskbar show it (before, only the open window had one).

### Changed
- **Title bar** follows the window's language (`browserutil 0.4.4 – browser settings` in English).
- **Confirmation** lists the features this write switches on, not the ones already applied.
- **README screenshots** are new:
  - all eleven supported browsers with their own logos and current versions, which ones run, and how many settings are applied;
  - Brave with its applied features switched on;
  - the title bar with the version;
  - features Brave has no setting for shown as unavailable, as the window shows them.

  The logos come from public sources with their licenses (`crates/gui/examples/icons/README.md`), never from a real PC.

## 0.4.3 - 2026-12-03

### Changed
- **README screenshots:** every screenshot is taken from the current window, in English only. They show applied features switched on with the "applied" chip, a plan that lists only what is new, and the history, revert and check views. The old screenshots, some of them in Czech, are removed.

## 0.4.2 - 2026-12-03

### Added
- **Version of the window:** in the title bar (`browserutil 0.4.2 – …`), in the file's properties (Explorer: Properties → Details: product name, version, description, copyright) and through `browserutil-gui --version` / `--help`.
- **LICENSE (MIT)**, also included in the release zip; **SECURITY.md** describes what browserutil changes on a computer.

### Changed
- **README:**
  - The browser table matches the verification report.
  - New "Before you apply" section: policies apply to the whole computer, Chrome and Firefox are daily browsers, extensions installed by policy cannot be uninstalled until they are reverted, how revert works.
- **Known limitations** updated for 0.4.1.
- **Firefox ESR** is no longer marked verified: it is not in the report, and apply refuses it.

### Fixed
- **Verification screenshots:** three screenshots of the policy pages (Chrome batch B, Edge batch A and B) showed a user-level policy of the test PC that is not browserutil's. That row is now covered.

## 0.4.1 - 2026-12-02

Fixes from a live check of the window on a real PC (task 0021).

### Fixed
- **Switches show what is applied:**
  - A feature that state.json lists as applied starts switched on, with an "applied" chip.
  - Switching it off adds its revert to the plan. Apply reverts first, then writes.
  - A setting it shares with a feature that stays on is kept, and the preview says so.
  - "Undo" of a write reverts only what that write switched on.
  - Opening a saved profile adds to what is applied and never switches an applied feature off.
- **Running / closed:** the window checks again every 3 seconds, so it shows a browser started or closed after the window opened as it is.
  - Executable paths are compared regardless of case, `/` vs `\`, the `\\?\` and `\??\` prefixes, a trailing separator, and 8.3 short names. New tests cover this.
- **Shortcut features** (custom icon, rename shortcuts, per-profile launchers): an old phase gate in the planner reported them as "not implemented". They are available now.
- **Launch switches:**
  - A switch of another feature (`--no-pings`) is now added to the per-profile launchers. It no longer replaces `--profile-directory`.
  - A feature that is only a launch switch used to look available but did nothing. It is now shown as unavailable, with the reason. This affects `privacy.hyperlink-pings`, `look.ui-scale` and `look.reduced-motion` on Chromium browsers.
- **Default search engine in Firefox-based browsers:** the catalog named a field that did not exist, so the feature was unavailable.
  - Engines that Firefox does not have are added.
  - Google, Bing and DuckDuckGo are not added again.
- **Floorp:** marked verified, as the report says.

### Added
- **Extension installs** (`ext.*`): force-installed through the browser's own policy.
  - **Chromium browsers:** `ExtensionInstallForcelist` from their store. Edge gets the Lite build of uBlock Origin unless `ext.edge-manifest-v2` is selected too.
  - **Firefox-based browsers:** `ExtensionSettings` from addons.mozilla.org.
  - **`ext.custom`:** takes extension ids (or `id;update_url`) and, for Firefox, https URLs of .xpi files.
  - **Removal:** a force-installed extension cannot be removed in the browser until it is reverted.
  - **Warning:** a plan that force-installs an extension warns about this in the command-line preview and in the window. The window also shows it on the feature itself.
  - **Presets:** uBlock Origin (`ext.adblock`) moved from `balanced` to `privacy`, so `privacy` and the presets above it install it. `balanced` installs no extension.
- **chrome://flags** (`look.force-dark-web`, `look.scrollbars`):
  - They are written to `browser.enabled_labs_experiments` in `User Data\Local State` while the browser is closed.
  - Other flags are kept, and revert restores the list.
  - The choice numbers were checked on Edge 158 and Brave 1.100 (headless, throwaway profiles).
- **userChrome.css** (`look.firefox-css`):
  - The chosen snippets go into a BrowserUtil block, between CSS comment markers, in each profile's `chrome\userChrome.css`. The rest of the file is kept.
  - Revert restores the file byte for byte. If browserutil created the file and folder, revert removes them.
- **Planner test:** it asserts that no feature is "not implemented" in any browser of the catalog.

## 0.4.0 - 2026-12-01

Every feature verified on every installed browser, in the browser itself (task 0017). The report with screenshots is [docs/VERIFICATION](docs/VERIFICATION/index.html).

### Verified
- 11 browsers: Edge, Chrome, Brave, Chromium, Vivaldi, Firefox, Firefox Developer Edition, Waterfox, Zen, Floorp, LibreWolf. Each ran on a throwaway profile, never a real one.
- **Level 1:** the browser's own policy page or policy engine (value, source, errors, deprecated) and the effective value of every preference.
- **Level 2:** screenshots of the new tab page, settings and the browser window.
- **Clean-up:** after each browser, the registry, `policies.json`, the profiles' `user.js`/`prefs.js` and every shortcut are back to the state before, compared byte for byte.

### Fixed
- **Choice parameters:** they were written as their key instead of their value. `DnsOverHttpsTemplates` got `quad9` instead of the URL, `EnhanceSecurityMode` got `balanced` instead of 1, and Firefox's DoH URL and theme were wrong the same way (#42).
- **Arithmetic templates:** `{megabytes * 1048576}` was written as text. It is computed now, and a template that cannot be read is never written (#42).
- **search.site-shortcuts:** it was never written (missing filters) (#42).
- **`--param` and the GUI parameters:** they reached shortcuts only, not policies or preferences (#42).
- **behave.page-languages:** Chromium reset the list at start. `intl.selected_languages` is written too (#43).
- **look.ui-scale (Gecko):** a number was ignored by a string pref (new `|string` filter) (#44).
- **privacy.tracking-protection-strict (Gecko):** it ended up as "Custom". Only the category is written now, and Firefox turns on every strict protection (#44).
- **LibreWolf:** preferences now go to `user.js`, and 258 of 259 work (#44).

### Changed
- **Managed-only policies:** the planner warns about policies that Chromium browsers honour on Windows only on a computer in a domain or MDM: home page, new tab page, startup, default search, `MetricsReportingEnabled`, `SiteSearchSettings` (#43, #46).
- **`plan`/`apply --profile-dir <path>`:** writes per-profile files to a profile given by path (#41).
- **Catalog notes, with the reason:**
  - Zen's own vertical tabs;
  - Floorp's tab scrolling and its Floorp Start new tab;
  - Firefox 160+ clearing `privacy.fingerprintingProtection`;
  - Developer Edition keeping telemetry on (the policy still applies);
  - `app.custom-name` changing only the tooltip of an existing shortcut;
  - deprecated Edge and Chrome policies (#43–#47).
- **`tools/verify/`:** the verification harness (CDP and Marionette clients, report generator).
- **Privacy guard in the harness:** right after the first, empty start of a throwaway profile its contents are recorded, and after every later run the profile is compared with them (`tools/verify/guard.py`). A new bookmark, a web page in the history or saved session, an autofill entry, an address, a card or a saved password stops the run, and its screenshots and the profile are deleted first. Windowed Chromium runs start with `--no-first-run --no-default-browser-check --disable-sync`, Edge runs headless only, and the report no longer captures extension, add-on or account pages. Background: Edge copied the default browser's data into a fresh profile on a windowed start (#49).

### Added
- **`ui.no-browser-import`:** the browser never copies bookmarks, passwords, history, open tabs or autofill data from another browser. Chromium `Import*` policies, Edge `ImportFavorites`/`ImportOpenTabs`/`ImportCookies`/… and `AutoImportAtFirstRun=4`, Firefox `DisableProfileImport`. Loaded without error on Chromium 158 and Waterfox 153. Not re-tested on Edge, where it would have meant copying the person's data again (#49).

## 0.3.1 - 2026-12-01

Polish of the window. Plans, writes and every rule are unchanged.

### Changed
- **Czech in the window:** feature titles and descriptions, category and preset names come from optional `cs:` fields in the catalog (`title`, `description`), with English as the fallback. Plan warnings, the reasons a feature is unavailable and "(absent)" values are also shown in Czech. The EN/CS switch changes all of them. The command line, the generated docs and the plans themselves stay in English.
- **Presets** are a wrapped row of equal pill buttons (the description shows on hover); "Clear selection" is a secondary button.
- **One Apply button:** the plan panel no longer has its own; Apply is in the bottom bar. The plan panel is narrower and shows how many values it would write.

## 0.3.0 - 2026-12-01

A new look for the window. What it does and every rule that guards a write or a revert are unchanged (the view-model, `engine` and `adapters` were not touched).

### Changed
- **Visual system:** dark and light palettes in Windows 11 style with one accent colour and state colours for verified, experimental, unsupported and risk (WCAG AA contrast), an 8 px grid and rounded corners. Inter (SIL OFL) is the text font and Phosphor (MIT) provides the icons; both are embedded, with their licences in `crates/gui/assets/` (#37).
- **Main window:** browser cards with the icon read from the executable, version and state chips; features as cards with switches, risk chips and the reason when unavailable, in collapsible sections with category icons and counts; feature search; presets as chips; a bottom bar with the number of selected changes, Preview and Apply (#37).
- **Plan, dialogs, revert, history and check:** the plan is a panel on the right with Apply on top; confirmations are modal dialogs, and reverting a whole browser or everything uses a danger button; revert, history and check are cards with status chips, empty states and loading skeletons (#38).
- **Window:** title, app icon, minimum size 880 x 560 (every button stays visible).
- **Screenshots** in the README come from real renders (`crates/gui/examples/screenshot.rs`), in Czech and English, dark and light.

## 0.2.1 - 2026-11-30

Fixes found in the first live test of the window (Waterfox, telemetry.usage-stats: apply, check, revert, all through the window).

### Fixed
- **Running state:** a browser shows as running only when a process runs from its own executable. Firefox and Firefox Developer Edition share `firefox.exe`, so both showed as running when only one did (`System::is_exe_running`).
- **The same unit in the confirmation and the result:** both count values (policies and prefs). Before, the dialog said 21 values and the result "2 values", which were state records. Results of write and revert are now in Czech or English like the rest of the window, and the revert result says "records".
- **"Apply" is above the plan table:** a long plan no longer pushes it out of sight. It also shows how many values it writes.
- **Waterfox and Zen are marked verified in the catalog,** as the README already said; the window showed them as experimental.
- **Accessibility:** the window exposes its controls to screen readers and UI Automation (eframe `accesskit`).

## 0.2.0 - 2026-11-30

### Added
- **The window, `browserutil-gui.exe`** (eframe/egui, a single executable without a web view):
  - detected browsers with version, path, running or closed, verified or experimental, and what is applied;
  - every feature by category, with its risk and the reason when a browser cannot take it;
  - presets (Just the browser ... Hardened = LibreWolf level ... Fortress) and feature parameters such as the icon or the launcher name;
  - a preview of the exact plan, with values of someone else that are kept and a warning when the browser runs;
  - apply, with a confirmation, an extra confirmation for daily browsers (Chrome, Firefox) and administrator rights only, offering a restart through UAC;
  - revert by feature, by browser (type its id) or everything (type `all`);
  - history, and a check that reports drift and values that came back;
  - profile save and load (`browserutil.yaml`), Czech and English, dark and light, and a log in `%LOCALAPPDATA%\browserutil\gui.log` (#30, #31, #33, #34).
- **`engine` crate:** planning, and every rule that guards a write or a revert, shared by the command line and the window, so neither can skip one (#29, #32). `engine::profile` holds the profile file (#34).
- **Releases contain `browserutil-gui.exe`.** `install.ps1` installs it with a Start menu shortcut (`-NoStartMenu` to leave the shortcut out), and the README shows a one-line install example.

### Changed
- **Rust 1.100.1** is pinned in `rust-toolchain.toml` and CI (eframe/egui 0.37 needs 1.95 or later).

## 0.1.4 - 2026-11-29

### Changed
- **Firefox (Release) is verified on a real machine (policies).** `DisableTelemetry` was applied, shown in `about:policies`, and reverted with `--feature`. Writing to Firefox still needs `--i-know-firefox-is-my-daily-browser`.

### Known limitations
- When `DisableTelemetry` takes effect while Firefox runs, Firefox itself discards its telemetry identifiers in `prefs.js` (`datareporting.dau.cachedUsageProfileID` / `GroupID`, `toolkit.telemetry.user_characteristics_ping.uuid`). browserutil never wrote them and does not restore them.

## 0.1.3 - 2026-11-29

### Added
- **Vivaldi** (policies only) can now be detected and written. It uses its own key `Software/Policies/Vivaldi` and is verified on a real machine: a policy was applied, shown on Vivaldi's policy page, and reverted (#26).

### Changed
- **Opera, Opera GX and DuckDuckGo are now listed as not supported.** Opera does not support enterprise policies at all, and DuckDuckGo's browser has neither policies nor a configuration file (#25).
- README and known limitations updated: Vivaldi supports only part of the Chromium policies; IceCat has no official Windows build.

## 0.1.2 - 2026-11-29

### Fixed
- **`revert` checks its work before marking a setting as reverted.** It reads each setting back after writing: registry value, `policies.json` policy, `user.js` block, `Preferences` key and shortcut. If browserutil's value is still there, the record stays applied and the revert warns and exits with 1. Before, it could report success for a value that was still on disk (#23).
- README: the install example had a stray backspace character instead of a backslash (still in 0.1.1).

### Added
- **`check` reports reverted values that came back** (`CAME BACK`, exit code 3). A browser update can bring back a file it had copied before the revert. That happened with Floorp: its staged update restored our `policies.json` after a revert. `Preferences` keys are not checked this way, because you can set the same value in the browser (#23).

## 0.1.1 - 2026-11-29

### Fixed
- **Revert of `prefs.js` for Gecko browsers** (Waterfox, Floorp, Zen, LibreWolf, Firefox, Developer Edition). Sometimes the browser drops a user value from `prefs.js` while it runs: when the value equals the default, or when a policy such as `DisableTelemetry` or `librewolf.cfg` makes it the locked default. The revert now puts the original value back; before, it was left at the default. Found on Firefox Developer Edition, where telemetry upload stayed enabled after a revert (#17, #19).
- **A browser's own `policies.json`** (LibreWolf) comes back byte for byte after a revert, not just with the same content (#20).

### Changed
- **The `Undo:` line after `apply`** suggests `revert --browser <id> --feature <the features this apply wrote>`. Before, it suggested `revert --browser <id>`, which also undid every earlier apply. The error after a partial write suggests the same command (#15).
- **Reverting a whole browser** (`revert --browser <id>` or `revert --all` without `--feature`) now lists what it covers and asks you to type the browser id, or `all`. With `--yes` it also needs `--i-know-this-reverts-everything`. Scripts that used `revert --browser <id> --yes` must add the flag or switch to `--feature` (#15).
- **LibreWolf can be written** (policies only) and is verified on a real machine. Firefox Developer Edition is verified too (#18, #19, #21).
- The README lists which browsers are verified on a real machine and which are experimental. `docs/ARCHITECTURE.md` lists the known limitations (#16).

### Tests
- Regression tests for every writable Gecko browser: a dropped pref is put back, a pref changed by a policy is reported and left, and a CRLF `prefs.js` keeps its line endings. Also tests for the exact undo line, for the printed undo command, and for the whole-browser revert guard.

## 0.1.0 - 2026-11-29

First release: `detect`, `plan`, `apply`, `revert`, `check`, `history`, `export` / `import` for Chromium, Edge, Brave, Chrome, Waterfox, Floorp, Zen, Firefox and Developer Edition on Windows.
