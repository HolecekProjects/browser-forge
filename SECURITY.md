# Security

## What Browser Forge changes on a computer

Browser Forge only uses configuration mechanisms the browsers support. It changes nothing until you
apply a plan, and it shows that plan first. These are the only places it writes:

| Where | What | Scope |
|---|---|---|
| `HKLM\SOFTWARE\Policies\<vendor>\<browser>` | Chromium browser policies (Chrome, Edge, Brave, Chromium, Vivaldi), including `ExtensionInstallForcelist` for `ext.*` features | **Every user of the computer** |
| `<install dir>\distribution\policies.json` | Firefox-based browser policies, including `ExtensionSettings` for `ext.*` features | **Every user of the computer** |
| `<profile>\Preferences` (Chromium) | Single keys, never ones the browser protects (MAC); only while the browser is closed | That profile |
| `User Data\Local State` (Chromium) | `browser.enabled_labs_experiments` (chrome://flags); only while the browser is closed | All profiles of that browser |
| `<profile>\user.js` (Gecko) | A block between `// BEGIN browser-forge` and `// END browser-forge`; only while the browser is closed | That profile |
| `<profile>\chrome\userChrome.css` (Gecko) | A block between `/* BEGIN browser-forge */` and `/* END browser-forge */` | That profile |
| Start menu and desktop shortcuts | Icon and description; per-profile launchers in a `Browser Forge` folder. A taskbar pin gets a new icon only | The current user |
| `%LOCALAPPDATA%\browser-forge\` | `state.json` (what was written and the value before it), verbatim backups of every file before its first change, and `gui.log` | The current user |

Writing to `HKLM` or `Program Files` needs administrator rights. A machine-wide policy applies to
every Windows user of the PC, and the browser then says it is "managed by your organization".

## What it never does

- It never patches browser binaries, injects code, or uses debugging ports or command-line
  switches from the safety list (`catalog/safety.yaml`), such as `--no-sandbox` or
  `--disable-web-security`.
- It never weakens a browser's security: policies and preferences on the safety list are refused,
  whatever the catalog says.
- It never sends your data anywhere and has no telemetry. The app itself (`browser-forge.exe`,
  `browser-forge-gui.exe`) uses no network. The one exception is the launcher
  (`browser-forge-launcher.exe`, started by the Start menu shortcut): since 1.1.0 it contacts
  `api.github.com` on every start to check for a newer release (no token, no personal data), and
  downloads an update only from this repository's GitHub releases, verified by SHA-256. To run with
  no network access at all, start `browser-forge-gui.exe` directly. The extensions you choose are
  downloaded by the browser itself from its store.
- It never deletes a file or key it did not create, and a value someone changed after the write
  is left alone on revert.

## Undoing a change

Every write is recorded in `state.json` together with the original value, and the original file
is copied first. `browser-forge revert` (or **Revert** in the window) restores the recorded values.
An extension installed by policy cannot be removed in the browser until its feature is reverted.

## Reporting a vulnerability

Report it privately through the repository's GitHub security advisories ("Report a
vulnerability"), not in a public issue. Include the Browser Forge version
(`browser-forge --version`), the browser and version, and the plan output (`browser-forge plan
--dry-run ...`). Do not include profile files or personal data.
