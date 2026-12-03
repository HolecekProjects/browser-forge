# Roadmap

## Phase 0 – Research & catalog (current)

- [x] Survey prior art (Just the Browser, chrome-debloat, Betterfox, BraveDebloater)
- [x] Architecture
- [x] Browser list with adapters, capabilities and paths (`catalog/browsers.yaml`)
- [x] Feature catalog, presets, safety rules (`catalog/`)
- [x] Validator + generated docs (`tools/catalog.py`)
- [x] Full research pass: raw inventories of every Chromium / Edge / Brave / Firefox policy and Firefox pref (`research/`, [RESEARCH.md](RESEARCH.md))
- [x] Catalog extended to look & feel, behaviour and LibreWolf/arkenfox-level hardening (197 features, presets `hardened` and `fortress`)
- [x] `tools/inventory.py check` – catalog names vs. upstream (found 3 dead policies + 1 wrong value)
- [ ] CI: run `inventory.py check`; weekly job that refreshes `research/` and opens an issue on changes
- [ ] Work through `docs/VERIFY.md`
- [ ] Breakage testing of `hardened` / `fortress` on common sites
- [ ] Mark per policy: supports *recommended* level? ignored on unmanaged Windows?

## Phase 1 – MVP (Windows, CLI)

Browsers: **Chrome, Edge, Brave, Firefox (all channels)**

- [x] Rust workspace skeleton: `catalog`, `detect`, `planner`, `adapters`, `cli` (`state` added with the first write path)
- [x] Detection on Windows: registry (`Uninstall`, `App Paths`), known install dirs incl. per-user Brave / Chromium and Edge in `Program Files (x86)`, Chromium profiles (`Local State`), Firefox `profiles.ini`, existing `HKLM` / `HKCU` policies
- [ ] `chromium-policy` adapter – Windows registry (HKLM + HKCU, mandatory + recommended): *planning and rendering (`.reg`) done, writing not yet*
- [ ] `gecko` adapter – `policies.json` merge + `user.js` block + `prefs.js` backup: *planning, rendering and writing done for Waterfox, Floorp, Zen and (behind `--i-know-firefox-is-my-daily-browser`) Firefox and Developer Edition (backups, state, revert incl. `prefs.js`, refused while the browser runs); LibreWolf (`overrides.cfg`), Nightly, ESR open*
- [ ] State store, revert (feature / browser / all): done for `chromium`, `edge`, `brave`, `chrome` / `HKLM` (Chrome behind `--i-know-chrome-is-my-daily-browser`) (`state.json`, `.reg` backup, `revert --feature|--browser|--all`); other browsers and drift detection open
- [ ] `shortcut` adapter (Windows `.lnk`): custom icon, name (description), per-profile launchers: *implemented for `.ico` / `.png` files of the user (state, backup, revert); built-in icon sets, resizing PNGs and the macOS / Linux variants open*
- [ ] CLI: `list` (alias `detect`), `validate`, `plan --dry-run` done; `apply` / `revert` / `history` work for `chromium`, `edge`, `brave` and (with a confirmation flag) `chrome` (HKLM, mandatory, administrator); Firefox and `export` open
- [ ] Golden-file tests: `plan` output and `.reg` for Chrome `balanced` exist (`crates/cli/tests/golden/`); `policies.json` / `user.js` goldens open. CI on `windows-latest` (`.github/workflows/rust.yml`: fmt, clippy, test on Windows + Linux)
- [ ] Release: signed checksums, `install.ps1` one-liner

## Phase 2 – GUI, Linux, more browsers

- [ ] Tauri GUI (tabs, diff dialog, presets, history)
- [ ] Linux: JSON policies in `/etc/...`, Firefox `/etc/firefox/policies`, `sudo` flow
- [ ] Flatpak / Snap support
- [ ] Chromium, ungoogled-chromium
- [ ] Firefox forks: LibreWolf (`overrides.cfg`), Waterfox, Floorp, Zen, IceCat
- [ ] Weekly CI job diffing vendor policy templates

## Later (v2)

- [ ] Vivaldi (once its policy support is complete)
- [ ] Opera / Opera GX via `chromium-prefs` (experimental flag)

## Phase 3 – macOS & Safari

- [ ] macOS detection, `.mobileconfig` generation + guided install
- [ ] Firefox on macOS (app bundle `distribution/`)
- [ ] Safari adapter (`defaults`, Full Disk Access check)

## Later / ideas

- Per-site exceptions UI (cookie / tracking allow-lists)
- Import/export of a personal profile (`browser-forge.yaml`): `export` / `import [--apply]` done; the parameters chosen are not kept in the state, so they are added by hand
- "Check" mode: `browser-forge check` done (compares every applied record with the machine: registry values, `policies.json`, the `user.js` block, `Preferences` keys, shortcut hashes; reads only, exit code 3 on drift); a recommended setting that was never applied is not reported, that is what `plan` is for
- Localisation (CZ, EN first)
