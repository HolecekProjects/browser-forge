<img src="docs/icon.png" width="96" alt="Browser Forge icon" align="right">

# Browser Forge

**WinUtil for web browsers.** One tool that removes AI, ads, telemetry and clutter from Chrome, Edge, Brave, Firefox and its forks – using only the configuration mechanisms the browsers officially support. Every change is shown before it is applied and can be reverted with one click.

> Status: **1.1.2, Windows.** A window (`browser-forge-gui.exe`) and a command line (`browser-forge.exe`) share one engine. See the browser table below for what is verified on a real machine, and [ROADMAP](docs/ROADMAP.md).

| Dark | Light |
|---|---|
| ![Browser Forge window, dark](docs/screenshots/main-dark.png) | ![Browser Forge window, light](docs/screenshots/main-light.png) |

## What it will do

- Detect installed browsers and profiles.
- Let you pick a preset or individual tweaks:

| Preset | For whom |
|---|---|
| **Minimal** | Just the browser: no AI, no sponsored content, no nags. Nothing you use breaks. |
| **Balanced** (recommended) | + no telemetry, low-risk privacy/security |
| **Privacy** | + strict tracking protection, no search suggestions, HTTPS-only, uBlock Origin (installed by policy). Some sites may need exceptions. |
| **Paranoid** | + no browser accounts, encrypted DNS, WebRTC protection, clear data on exit |
| **Hardened** | + LibreWolf-level hardening: resist fingerprinting, strict HTTPS/TLS, no DRM/WebGPU, proxy-leak protection |
| **Fortress** | + arkenfox optional hardening: no JIT, no WebAssembly, no WebGL/WebRTC, always private. Many sites break. |

  Add-ons: **Performance**, **Customization**.

- Personalise: custom browser **icon** and launcher name, per-profile launchers, theme colour, dark mode, vertical tabs, new-tab page, tab/download behaviour.

- Show a diff, apply, keep a backup, revert any time.
- Export the same configuration as `.reg`, `policies.json`, `user.js` or `.mobileconfig` if you prefer to apply it yourself.

## Browsers

Status in v1.1.0 (Windows):

**Feature-by-feature verification** (every feature on every browser, checked in the browser itself, with screenshots): [docs/VERIFICATION](docs/VERIFICATION/index.html). All eleven installed browsers are done: Edge, Chrome, Brave, Chromium, Vivaldi, Firefox, Firefox Developer Edition, Waterfox, Zen, Floorp and LibreWolf. Window screenshots of the browser UI are included for Brave, Chromium and every Firefox-based browser. Edge was checked headless only: started with a window, it imports the default browser's data into a fresh profile.

| Status | Browsers | Verified in the browser (report, 2026-12-01) |
|---|---|---|
| **Verified on a real machine** | Edge 158 | 83 ✅, 3 ⚠️, 4 ❌. Headless only (with a window Edge imports the default browser's data). |
| | Chrome 158 | 75 ✅, 3 ⚠️, 6 ❌. A daily browser: writes need `--i-know-chrome-is-my-daily-browser`. |
| | Brave 1.100 | 78 ✅, 1 ⚠️, 4 ❌. |
| | Chromium 158 | 59 ✅, 1 ⚠️, 5 ❌. |
| | Vivaldi (Chromium 156) | 52 ✅, 3 ⚠️, 5 ❌. Vivaldi implements only part of the Chromium policies. |
| | Firefox 161 | 126 ✅, 3 ⚠️, 0 ❌. A daily browser: writes need `--i-know-firefox-is-my-daily-browser`. |
| | Firefox Developer Edition 162 | 125 ✅, 4 ⚠️, 0 ❌. Same confirmation as Firefox. |
| | LibreWolf 160 | 124 ✅, 2 ⚠️, 2 ❌. Preferences go to `user.js`. |
| | Waterfox 153 | 126 ✅, 2 ⚠️, 0 ❌. |
| | Zen 1.24 | 125 ✅, 3 ⚠️, 0 ❌. |
| | Floorp 12 | 121 ✅, 3 ⚠️, 3 ❌. |
| **Catalog + adapter only (experimental, not written)** | Firefox ESR, Firefox Nightly, ungoogled-chromium, IceCat | Unit-tested, never run against a real install; `apply` refuses them. |
| **Later** | Safari | Phase 3 (macOS `defaults`). |
| **Not supported** | Opera, Opera GX, DuckDuckGo | No policy support and no configuration file. |
| **Never** | Tor Browser, Mullvad Browser, Mercury, Ghostery Private Browser | Tor/Mullvad: any change weakens anonymity. Mercury: nothing to configure. Ghostery: discontinued. |

✅ works, ⚠️ works with a caveat, ❌ does not work in that browser (the reason is in the report). Mechanisms added in 0.4.1 (extension installs, chrome://flags in `Local State`, `userChrome.css`) are covered by tests; chrome://flags were checked live on Edge 158 and Brave 1.100, the rest is not yet in the report.

## Before you apply

- **Policies apply to the whole computer.** Browser Forge writes machine-wide policies (`HKLM`, the browser's `distribution\policies.json`), so they affect every Windows user of this PC, and the browser says it is "managed by your organization". It needs administrator rights.
- **Chrome and Firefox are treated as daily browsers.** They need an extra confirmation (`--i-know-chrome-is-my-daily-browser`, `--i-know-firefox-is-my-daily-browser`, or the extra question in the window).
- **Extensions are installed by policy.** uBlock Origin (in the Privacy preset and above) and the other `ext.*` features force-install the extension: it cannot be uninstalled or disabled in the browser until the feature is reverted.
- **Close the browser** before writing its profile files (`Preferences`, `Local State`, `user.js`, `userChrome.css`); Browser Forge refuses while it runs.
- **Everything can be reverted.** Each write is recorded with the value before it in `%LOCALAPPDATA%\browser-forge\state.json`, and the original files are copied there first. `revert` (or **Revert** in the window) puts the values back; a value someone changed since is left alone and reported.

Known limitations: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md#known-limitations-in-v110).

Full details: [docs/BROWSERS.md](docs/BROWSERS.md)

## Features

**197 features in 13 categories** – telemetry, AI, ads & promotions, privacy, security, hardening, accounts, interface, look & feel, tabs & downloads, performance, search, extensions.

→ [docs/FEATURES.md](docs/FEATURES.md) (support matrix per browser + exact policy/pref names)
→ [docs/RESEARCH.md](docs/RESEARCH.md) (what each browser can be configured with, sources, findings)
→ [docs/VERIFY.md](docs/VERIFY.md) (open research items)

**Tested on real installs (partial results):**

| Feature | Browser | Result |
|---|---|---|
| `look.newtab-background`, `look.newtab-top-sites` | Edge 158 | Edge (tested 2026-11-29, Edge 158, Windows 11 Home): registry write verified (HKLM read-back, `check` shows no drift); not checked in `edge://policy`; visual effect not confirmed on the test profile (page looked the same with and without the policies). |

## Principles

- **No forks, no patching.** Only vendor-supported policies and prefs.
- **Never touch updates, TLS or Safe Browsing.** Enforced by [`catalog/safety.yaml`](catalog/safety.yaml) and CI.
- **You stay in control.** Settings are applied as *recommended* where possible so you can still change them in the browser.
- **Everything is reversible** and logged.

## Repository layout

```
catalog/            the knowledge base (YAML)
  browsers.yaml     browsers, adapters, paths per OS
  features/*.yaml   features by category
  presets.yaml      presets and add-ons
  extensions.yaml   extension IDs per store
  safety.yaml       forbidden policies / prefs
docs/
  ARCHITECTURE.md   how it works
  ROADMAP.md
  FEATURES.md       generated
  BROWSERS.md       generated
  VERIFY.md         generated
  RESEARCH.md       research pass: sources, inventory, findings
research/           raw inventories of every upstream policy / pref (CSV)
tools/catalog.py    validator + doc generator
tools/inventory.py  builds research/*.csv, checks catalog names and extension IDs
tools/collect/      read-only scripts that collect facts from real browser installs
```

## Install (Windows)

Each release has `browser-forge-<version>-windows-x64.zip` (the command line `browser-forge.exe`,
the window `browser-forge-gui.exe` and the launcher `browser-forge-launcher.exe`) and a `SHA256SUMS`
file. `install.ps1` downloads them, **refuses to go on unless the zip's SHA-256 is the listed one**,
checks that the executable runs, copies the programs to `%LOCALAPPDATA%\Programs\browser-forge` (no
administrator rights) and adds a **Browser Forge** shortcut to the Start menu and the desktop that
starts the launcher (`-NoStartMenu` / `-NoDesktopShortcut` leave them out). The user PATH is
changed only with `-AddToPath`; `-Uninstall` removes everything it added again.

```powershell
powershell -ExecutionPolicy Bypass -File install.ps1 -AddToPath
# from files you downloaded yourself (also for a private repository, e.g. with `gh release download`):
powershell -File install.ps1 -ZipPath .\browser-forge-1.1.0-windows-x64.zip -SumsPath .\SHA256SUMS
```

One line, once the repository and its releases are public (an example; read a script before you
run it from the internet):

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/HolecekProjects/browser-forge/main/install.ps1))) -AddToPath
```

## Automatic updates

The **Browser Forge** shortcuts start `browser-forge-launcher.exe`, a small program without a window:

1. It asks GitHub for the latest release of this repository (waits at most 3 s, no token).
2. If that release is newer than the installed one, it downloads the zip and `SHA256SUMS` of that
   release, only over HTTPS and only from `github.com/HolecekProjects/browser-forge/releases`,
   **checks the SHA-256**, unpacks the zip into a new folder next to the installation
   (`browser-forge.update-<version>`) and only then switches the files over. The previous files stay
   as `*.old`; if any step fails, nothing is switched. The launcher is updated with the app.
3. A download that fails (a connection that breaks off) is tried again twice, 2 s apart, before the installed version is started. Without internet, at the GitHub API limit or on any other error it changes nothing.
4. It then starts `browser-forge-gui.exe` from its own folder **as administrator** (the UAC prompt)
   and ends. It never starts anything else.

What it did is written to `%LOCALAPPDATA%\browser-forge\launcher.log`, including the repeated tries and a line `SHA-256 verified <hash>` before the files are switched. While the window is open, the
launcher does not update. To skip updates, start `browser-forge-gui.exe` directly. The checksum comes
from the same release as the zip: it protects against a damaged or mismatched download, not
against someone who controls the repository.

## The window

`browser-forge-gui.exe` (Start menu: **Browser Forge**) shows the detected browsers on the left and,
for the selected one, every feature of the catalog by category, with its risk and the reason when
the browser cannot take it. Czech and English, dark and light.

- **Preset** fills the checks from a preset (Just the browser, Balanced, Privacy, Paranoid,
  Hardened = LibreWolf level, Fortress); any checks make a custom selection. Features with a
  parameter (custom icon, launcher name) show an input when checked.
- **Preview plan** shows exactly what would be written: where (registry key, `Preferences` /
  `user.js` file, shortcut), the value now and the new one, values of someone else that are kept,
  and a warning when the browser runs.
- **Apply** asks once more with a summary; for Chrome and Firefox (daily browsers) it needs an
  extra confirmation. It writes only with administrator rights: without them the window is read
  only and offers **Restart as administrator** (Windows asks through UAC). The result lists the
  backups and offers **Undo this write**.
- **Revert** undoes one feature, everything for a browser (type its id) or everything (type
  `all`), with the same rules as the command line. **History** lists every write; **Check** finds
  values that drifted or came back after a browser update.
- **Profile** saves the selection as `browser-forge.yaml` (the same file as `export` / `import`) and
  loads it back. The window logs what it does to `%LOCALAPPDATA%\browser-forge\gui.log`.

| Plan | Confirmation |
|---|---|
| ![plan](docs/screenshots/preview-dark.png) | ![confirmation](docs/screenshots/ask-light.png) |

| Revert | History | Check |
|---|---|---|
| ![revert](docs/screenshots/revert-dark.png) | ![history](docs/screenshots/history-light.png) | ![check](docs/screenshots/check-dark.png) |

The window is also in Czech (**CZ** in the top bar). The screenshots show sample data, not a real machine.

The checksum file comes from the same place as the zip, so it catches a damaged download, not a
malicious release: compare the SHA-256 shown with the one in the release notes. The release is
built by `.github/workflows/release.yml` from a tag `vX.Y.Z` that matches the version in
`Cargo.toml`; `tools/package-release.ps1` packs it (also usable locally).

## Command line (Rust)

```sh
cargo run -p browser-forge-cli -- list
cargo run -p browser-forge-cli -- plan --preset balanced --browser chrome --dry-run
cargo run -p browser-forge-cli -- plan --preset balanced --browser chrome --dry-run --scope user --json
```

`plan` only shows what would change; nothing is written. `apply` and `revert` need an
administrator command prompt (right-click **Terminal** → **Run as administrator**) and `--yes` or
an interactive confirmation. **Chrome** needs `--i-know-chrome-is-my-daily-browser` as well:

```sh
browser-forge apply --preset minimal --browser edge         # shows the plan, asks, backs up, writes
browser-forge history                                       # what was written, before and after
browser-forge revert --browser edge --feature look.newtab-background  # undo one apply: the command printed after it ("Undo:")
browser-forge revert --browser edge                         # everything ever written for Edge: asks you to type "edge";
                                                          #   with --yes it also needs --i-know-this-reverts-everything
browser-forge check                                         # did an update bring anything back? (exit code 3 if so)
browser-forge export > browser-forge.yaml                     # your profile: the features applied here
browser-forge import browser-forge.yaml                       # the plan for it (nothing is written)
browser-forge import browser-forge.yaml --apply               # apply it, same confirmations as apply
```

A profile file only selects (`preset: none` or a preset, add-ons, `enable`, `disable`, `params`)
per browser. It cannot carry a confirmation or a flag (`--yes`, `--i-know-...` stay on the command
line), unknown keys, features, browsers and parameters are errors, and `import` runs the ordinary
`plan` / `apply`, so every safety rule applies. `export` reads `state.json`; the parameters you
chose are not recorded, add them under `params:`.

`apply` / `revert` write the Chromium browsers (registry, `Preferences`, `Local State`), and the Gecko browsers Waterfox, Floorp, Zen and LibreWolf (`policies.json`, the `user.js` block and the `userChrome.css` block). Firefox and Firefox Developer Edition need `--i-know-firefox-is-my-daily-browser`. Nightly, ESR and the rest are refused for now
(see [ARCHITECTURE.md](docs/ARCHITECTURE.md#current-implementation-phase-1-skeleton)).
Checks: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.

## Working on the catalog

```sh
pip install pyyaml
python3 tools/catalog.py validate   # schema, safety rules, presets
python3 tools/catalog.py docs       # regenerate docs/FEATURES.md, BROWSERS.md, VERIFY.md
python3 tools/inventory.py check    # every policy / pref name still exists upstream
```

Adding a setting = adding a few lines of YAML. See the schema in [ARCHITECTURE.md](docs/ARCHITECTURE.md#1-catalog-data-no-code).

## Credits

Built on research from [Just the Browser](https://github.com/corbindavenport/just-the-browser), [chrome-debloat](https://github.com/yashgorana/chrome-debloat), [Betterfox](https://github.com/yokoffing/Betterfox), [arkenfox](https://github.com/arkenfox/user.js), [BraveDebloater](https://github.com/osfv/BraveDebloater) and inspired by [WinUtil](https://github.com/ChrisTitusTech/winutil).

## Security

What Browser Forge changes on a computer, and how to report a problem: [SECURITY.md](SECURITY.md).

## License

MIT, see [LICENSE](LICENSE).
