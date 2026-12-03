# Supported browsers

> Generated from `catalog/browsers.yaml`. Do not edit by hand.

| Browser | Engine | Adapter | Writes | Phase | Verified |
|---|---|---|---|---|---|
| Google Chrome | blink | `chromium-policy` | policies, prefs_file, shortcut, flags | 1 | yes |
| Microsoft Edge | blink | `chromium-policy` | policies, prefs_file, shortcut, flags | 1 | yes |
| Brave | blink | `chromium-policy` | policies, prefs_file, shortcut, flags | 1 | yes |
| Vivaldi | blink | `chromium-policy` | policies | 2 | yes |
| Chromium | blink | `chromium-policy` | policies, prefs_file, shortcut, flags | 2 | yes |
| ungoogled-chromium | blink | `chromium-policy` | policies, prefs_file, shortcut, flags | 2 | no |
| Firefox (Release, Beta) | gecko | `gecko` | policies, prefs, shortcut, userchrome | 1 | yes |
| Firefox ESR | gecko | `gecko` | policies, prefs, shortcut, userchrome | 1 | no |
| Firefox Developer Edition | gecko | `gecko` | policies, prefs, shortcut, userchrome | 1 | yes |
| Firefox Nightly | gecko | `gecko` | policies, prefs, shortcut, userchrome | 1 | no |
| LibreWolf | gecko | `gecko` | policies, prefs, overrides_cfg, shortcut, userchrome | 2 | yes |
| Waterfox | gecko | `gecko` | policies, prefs, shortcut, userchrome | 2 | yes |
| Floorp | gecko | `gecko` | policies, prefs, shortcut, userchrome | 2 | yes |
| Zen Browser | gecko | `gecko` | policies, prefs, shortcut, userchrome | 2 | yes |
| GNU IceCat | gecko | `gecko` | policies, prefs, shortcut, userchrome | 2 | no |
| Safari | webkit | `safari-defaults` | defaults | 3 | no |

## Paths

### Google Chrome
- **policy_store**
  - windows: `HKLM\SOFTWARE\Policies\Google\Chrome`
  - linux: `/etc/opt/chrome/policies/managed/`
  - macos: `com.google.Chrome`
- **user_data**
  - windows: `%LOCALAPPDATA%\Google\Chrome\User Data`
  - linux: `~/.config/google-chrome`
  - macos: `~/Library/Application Support/Google/Chrome`
- ⚠️ Canary on Windows uses the same policy key as Stable.
- ⚠️ Some policies are ignored on Windows machines that are not domain-joined / cloud-managed (see docs/ARCHITECTURE.md "Unmanaged Windows").

### Microsoft Edge
- **policy_store**
  - windows: `HKLM\SOFTWARE\Policies\Microsoft\Edge`
  - linux: `/etc/opt/edge/policies/managed/`
  - macos: `com.microsoft.Edge`
- **user_data**
  - windows: `%LOCALAPPDATA%\Microsoft\Edge\User Data`
  - linux: `~/.config/microsoft-edge`
  - macos: `~/Library/Application Support/Microsoft Edge`
- ⚠️ MetricsReportingEnabled is obsolete in Edge; use DiagnosticData instead.

### Brave
- **policy_store**
  - windows: `HKLM\SOFTWARE\Policies\BraveSoftware\Brave`
  - linux: `/etc/brave/policies/managed/`
  - macos: `com.brave.Browser`
- **user_data**
  - windows: `%LOCALAPPDATA%\BraveSoftware\Brave-Browser\User Data`
  - linux: `~/.config/BraveSoftware/Brave-Browser`
  - macos: `~/Library/Application Support/BraveSoftware/Brave-Browser`
- ⚠️ Brave ships its own adblock (Shields), so extension features default to off for Brave.

### Vivaldi
- **policy_store**
  - windows: `HKLM\SOFTWARE\Policies\Vivaldi`
  - linux: `/etc/opt/vivaldi/policies/managed/`
  - macos: `com.vivaldi.Vivaldi`
- **user_data**
  - windows: `%LOCALAPPDATA%\Vivaldi\User Data`
  - linux: `~/.config/vivaldi`
  - macos: `~/Library/Application Support/Vivaldi`
- ⚠️ Reads Chromium policies from its own key Software/Policies/Vivaldi (ADMX templates exist); support is partial, some Chromium policies are reported to have no effect.
- ⚠️ Only policies are written; Preferences keys of Vivaldi are not in the catalog.
- ⚠️ Tested on Windows 11, Vivaldi 8.3.4191.47 (per-user install), 2026-11-29: privacy.network-prediction wrote NetworkPredictionOptions = 2 to HKLM; its policy page showed it (Platform, Machine, Mandatory, OK); revert --feature removed the value and the key Browser Forge created.

### Chromium
- **policy_store**
  - windows: `HKLM\SOFTWARE\Policies\Chromium`
  - linux: `/etc/chromium/policies/managed/`
  - macos: `org.chromium.Chromium`
- **user_data**
  - windows: `%LOCALAPPDATA%\Chromium\User Data`
  - linux: `~/.config/chromium`
  - macos: `~/Library/Application Support/Chromium`

### ungoogled-chromium
- **policy_store**
  - windows: `HKLM\SOFTWARE\Policies\Chromium`
  - linux: `/etc/chromium/policies/managed/`
  - macos: `org.chromium.Chromium`
- **user_data**
  - windows: `%LOCALAPPDATA%\Chromium\User Data`
  - linux: `~/.config/chromium`
  - macos: `~/Library/Application Support/Chromium`
- ⚠️ Shares the policy store with Chromium. Most Google-service features are already removed; the planner can skip them.

### Firefox (Release, Beta)
- **policy_store**
  - windows: `<install dir>\distribution\policies.json  (or HKLM\SOFTWARE\Policies\Mozilla\Firefox if already GPO-managed)`
  - linux: `/etc/firefox/policies/policies.json`
  - macos: `Firefox.app/Contents/Resources/distribution/policies.json`
- **install_dir**
  - windows: `%ProgramFiles%\Mozilla Firefox`
  - linux: `/usr/lib/firefox, /usr/lib64/firefox, /opt/firefox`
  - macos: `/Applications/Firefox.app`
- **profiles**
  - windows: `%APPDATA%\Mozilla\Firefox`
  - linux: `~/.mozilla/firefox`
  - macos: `~/Library/Application Support/Firefox`
- ⚠️ Profiles are listed in profiles.ini inside the profile root. user.js goes into each selected profile.
- ⚠️ Firefox Snap reads /etc/firefox/policies. Flatpak reads /app/etc/firefox via the org.mozilla.firefox.systemconfig extension.
- ⚠️ Newer Firefox versions on Linux may use an XDG profile root (~/.config/mozilla/firefox). Detect both.
- ⚠️ Tested on Windows 11, Firefox 161, 2026-11-29: telemetry.usage-stats (DisableTelemetry in policies.json + user.js block) shown in about:policies; revert --feature removed policies.json, distribution and user.js and put back the 14 prefs Firefox had copied; registry unchanged.
- ⚠️ When DisableTelemetry takes effect while Firefox runs, Firefox itself discards its telemetry identifiers in prefs.js (datareporting.dau.cachedUsageProfileID / cachedUsageProfileGroupID become placeholder values, toolkit.telemetry.user_characteristics_ping.uuid is removed). Browser Forge never wrote them and does not restore them; Firefox creates new ones if telemetry is enabled again.

### Firefox ESR
- **policy_store**
  - windows: `<install dir>\distribution\policies.json`
  - linux: `/etc/firefox/policies/policies.json`
  - macos: `Firefox.app/Contents/Resources/distribution/policies.json`
- **install_dir**
  - windows: `%ProgramFiles%\Mozilla Firefox`
  - linux: `/usr/lib/firefox-esr`
- **profiles**
  - windows: `%APPDATA%\Mozilla\Firefox`
  - linux: `~/.mozilla/firefox`
  - macos: `~/Library/Application Support/Firefox`
- ⚠️ ESR lags behind release; newer policies (GenerativeAI, AIControls, VisualSearchEnabled) may be unknown and are then ignored.

### Firefox Developer Edition
- **policy_store**
  - windows: `<install dir>\distribution\policies.json`
  - macos: `Firefox Developer Edition.app/Contents/Resources/distribution/policies.json`
- **install_dir**
  - windows: `%ProgramFiles%\Firefox Developer Edition`
  - macos: `/Applications/Firefox Developer Edition.app`
- **profiles**
  - windows: `%APPDATA%\Mozilla\Firefox`
  - linux: `~/.mozilla/firefox`
  - macos: `~/Library/Application Support/Firefox`
- ⚠️ Uses its own dev-edition-default profile inside the shared profile root.
- ⚠️ Tested on Windows 11, Developer Edition 162: policies.json (DisableTelemetry) verified in about:policies, 2026-11-29; user.js prefs not verified in about:config. Revert of telemetry.usage-stats removed policies.json and user.js; it left out two prefs.js values the browser had dropped (restored by hand, fixed in #17).

### Firefox Nightly
- **policy_store**
  - windows: `<install dir>\distribution\policies.json`
  - macos: `Firefox Nightly.app/Contents/Resources/distribution/policies.json`
- **install_dir**
  - windows: `%ProgramFiles%\Firefox Nightly`
  - macos: `/Applications/Firefox Nightly.app`
- **profiles**
  - windows: `%APPDATA%\Mozilla\Firefox`
  - linux: `~/.mozilla/firefox`
  - macos: `~/Library/Application Support/Firefox`

### LibreWolf
- **policy_store**
  - windows: `<install dir>\distribution\policies.json`
  - linux: `/etc/librewolf/policies/policies.json`
  - macos: `LibreWolf.app/Contents/Resources/distribution/policies.json`
- **overrides_cfg**
  - windows: `%USERPROFILE%\.librewolf\librewolf.overrides.cfg`
  - linux: `~/.librewolf/librewolf.overrides.cfg  (Flatpak - ~/.var/app/io.gitlab.librewolf-community/.librewolf/librewolf.overrides.cfg)`
  - macos: `~/.librewolf/librewolf.overrides.cfg`
- **install_dir**
  - windows: `%ProgramFiles%\LibreWolf`
- **profiles**
  - windows: `%APPDATA%\librewolf`
  - linux: `~/.librewolf`
  - macos: `~/Library/Application Support/librewolf`
- ⚠️ user.js in the profile is honoured (258 of 259 catalog prefs verified 2026-12-01, LibreWolf 160); prefs that librewolf.cfg sets with pref() at every start win over user.js and need librewolf.overrides.cfg.
- ⚠️ Already hardened. Most telemetry/promotion features are no-ops; the planner should report "already default".
- ⚠️ Prefs go into librewolf.overrides.cfg (can also override locked prefs), not user.js.
- ⚠️ LibreWolf does not read /etc/firefox/policies.
- ⚠️ Tested on Windows 11, LibreWolf 160.0.1, 2026-11-29: ai.visual-search (VisualSearchEnabled) merged into LibreWolf's own policies.json (23 policies kept, DisableTelemetry already set by LibreWolf), check as written, revert --feature gave back every file and the registry byte for byte. Prefs (librewolf.overrides.cfg) are not written yet.

### Waterfox
- **policy_store**
  - windows: `<install dir>\distribution\policies.json`
  - macos: `Waterfox.app/Contents/Resources/distribution/policies.json`
- **install_dir**
  - windows: `%ProgramFiles%\Waterfox`
- **profiles**
  - windows: `%APPDATA%\Waterfox`
  - linux: `~/.waterfox`
  - macos: `~/Library/Application Support/Waterfox`
- ⚠️ Tested on Windows 11 (2026-11-25 and with the window on 2026-11-30): telemetry.usage-stats and the new tab features applied, checked and reverted; policies.json, user.js and prefs.js came back as they were.
- ⚠️ ESR-based. Betterfox reports Waterfox sometimes resets prefs after restart; prefer policies where possible.

### Floorp
- **policy_store**
  - windows: `<install dir>\distribution\policies.json`
  - macos: `Floorp.app/Contents/Resources/distribution/policies.json`
- **install_dir**
  - windows: `%ProgramFiles%\Ablaze Floorp`
- **profiles**
  - windows: `%APPDATA%\Floorp`
  - linux: `~/.floorp`
  - macos: `~/Library/Application Support/Floorp`

### Zen Browser
- **policy_store**
  - windows: `<install dir>\distribution\policies.json`
  - macos: `Zen.app/Contents/Resources/distribution/policies.json`
- **install_dir**
  - windows: `%ProgramFiles%\Zen Browser`
- **profiles**
  - windows: `%APPDATA%\zen`
  - linux: `~/.zen`
  - macos: `~/Library/Application Support/zen`
- ⚠️ Tested on Windows 11 (2026-11-26): policies applied and reverted; Zen.lnk shortcut icon applied and reverted byte for byte.
- ⚠️ Betterfox maintains a Zen-specific user.js; use it as the reference for zen.* prefs.

### GNU IceCat
- **profiles**
  - linux: `~/.mozilla/icecat`
- ⚠️ Linux only in practice. Already de-Mozilla'd; most features are no-ops.

### Safari
- **policy_store**
  - macos: `com.apple.Safari (sandboxed: ~/Library/Containers/com.apple.Safari/Data/Library/Preferences)`
- ⚠️ Writing Safari prefs needs Full Disk Access for the tool. A .mobileconfig profile is the alternative.
- ⚠️ Requires a Mac (or cloud Mac) for development and testing.

## Not supported

| Browser | Reason |
|---|---|
| opera | Does not support enterprise policies at all (Opera forum moderators, Jamf community; checked 2026-11-29); only editing the profile Preferences file would be possible, which an update can break. |
| opera-gx | Same as Opera. |
| duckduckgo | No policy support and no configuration file: DuckDuckGo's own deployment help covers only setting DuckDuckGo as the search engine of other browsers (checked 2026-11-29). Windows build is MSIX on the system web engine; nothing for the tool to set. |
| tor-browser | Changing any setting makes the fingerprint unique and weakens anonymity. |
| mullvad-browser | Same as Tor Browser: uniform fingerprint is the protection. |
| arc | Development ended. |
| ghostery | Ghostery Private Browser was discontinued (Dec 2024) and gets no security updates. |
| mercury | Niche Firefox build with compiler optimizations; there is no configuration for the tool to add and it depends on a single maintainer. |
| ai-browsers | Comet, Atlas, Opera Neon, Dia - AI is the product; nothing to strip and APIs change fast. |
