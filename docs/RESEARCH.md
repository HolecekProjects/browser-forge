# Research: what can be configured in each browser

Research pass of **2026-11-23**. The goal was to list everything each supported browser lets you change by vendor-supported means, from cosmetics (icon, colours, layout) up to LibreWolf / arkenfox-level hardening, and then turn the useful parts into the catalog.

Results:

- **Raw inventories** in [`research/`](../research), i.e. every policy and pref that exists, machine-readable.
- **Curated catalog** in [`catalog/features/`](../catalog/features): 197 features (up from 87), reference in [FEATURES.md](FEATURES.md).
- **Automatic name check.** `python3 tools/inventory.py check` cross-checks every catalog policy and pref against the inventories.

## 1. Sources

All sources are primary (vendor source code or official docs) or the reference hardening projects. Snapshot commits:

| Source | What it gives | Snapshot |
|---|---|---|
| `chromium/chromium` `components/policy/resources/templates/policy_definitions/` | All Chromium/Chrome policies with types, values, platforms and status | `64f6e902` (2026-11-23) |
| `brave/brave-core` `…/policy_definitions/BraveSoftware/` | Brave-only policies | `cf718e9` (2026-11-23) |
| Microsoft Edge Policy Templates (`msedge.admx`) | Every Edge policy defined for Windows, with value type and range | downloaded 2026-11-24 (Edge 158.0.4370.33), see `research/README.md` |
| learn.microsoft.com `deployedge/microsoft-edge-policies` | Per-policy value pages (reference only; lists policies for all platforms) | fetched 2026-11-23 (Edge 159) |
| `mozilla/enterprise-admin-reference` | Current Firefox policy reference (the `policy-templates` docs are marked outdated) | `79c2833` (2026-11-19) |
| `mozilla-firefox/firefox` `StaticPrefList.yaml`, `all.js`, `firefox.js` | Every pref Firefox defines, with defaults | `05ea3f8e` (2026-11-23) |
| `arkenfox/user.js` | Hardening reference (v144) | `06914fb` |
| `yokoffing/Betterfox` (Securefox, Fastfox, Peskyfox, Smoothfox) | Privacy, performance and UI tweaks | `067172a` |
| `codeberg.org/librewolf/settings` `librewolf.cfg` | What LibreWolf changes (cfg 8.6) | `590dd1c` |
| `zen-browser/desktop` `prefs/` | Zen-specific prefs | `259be3a` |
| `ungoogled-software/ungoogled-chromium` `docs/flags.md` | ungoogled-only switches and flags | `cee9927` |
| Apple Device Management docs, Safari support pages, CIS macOS benchmark | Safari keys | 2026-11-23 |

## 2. What exists (inventory size)

| Browser family | Mechanism | Items | Live on desktop |
|---|---|---|---|
| Chromium (Chrome, Chromium, ungoogled, base for Edge/Brave) | Enterprise policies | 749 | 532 (177 removed, 40 deprecated) |
| Edge | Enterprise policies | 805 | 681 (100 obsolete, 24 deprecated); **334 are Edge-only** |
| Brave | Brave-only policies (on top of Chromium) | 30 | 29 |
| ungoogled-chromium | Extra switches / chrome://flags | ~55 | all |
| Firefox (all channels and forks) | Enterprise policies | 139 | 139 |
| Firefox | Prefs defined by Firefox | 5,821 | n/a |
| Firefox | Prefs used by arkenfox + Betterfox + LibreWolf + Zen | 1,619 lines | n/a |
| Safari | `defaults` keys (no public list) | ~25 known | needs Full Disk Access |

Most of these are enterprise plumbing: SSO, Kerberos, connectors, kiosk, IE mode, ChromeOS. After filtering, roughly **150 Chromium policies, 120 Edge-only policies, all 30 Brave policies, ~60 Firefox policies and ~450 Firefox prefs** are relevant to a home user. Those are what the catalog covers.

## 3. What each browser lets us change

| Browser | Channels the tool can use | Features in catalog (✅ / 🔍) | Notes |
|---|---|---|---|
| Chrome | policies, launcher switches, `Local State` flags, `Preferences` (experimental) | 97 / 6 | Rich on telemetry/AI/privacy, **poor on cosmetics**: no policy for dark UI, compact mode, vertical tabs. Some policies are ignored on unmanaged Windows. |
| Edge | same as Chrome | 110 / 6 | Largest policy surface (Copilot, sidebar, shopping, sleeping tabs, enhanced security mode, scareware blocker, mouse gestures). |
| Brave | same + Brave policies | 91 / 4 | Shields defaults (ads, fingerprinting, HTTPS, referrers, 1P storage) are all policy-controlled since Brave 1.8x. |
| Chromium / ungoogled | policies + flags | 74 / 4 · 82 / 4 | ungoogled exposes ~30 extra UI/privacy flags (popups-to-tabs, close confirmation, fingerprinting noise…). |
| Firefox + forks | policies, `user.js` prefs, `userChrome.css` | 134 / 2 | By far the most configurable: almost every UI and engine switch is a pref. |
| LibreWolf | policies + `librewolf.overrides.cfg` | 133 / 2 | Already hardened; the planner reports "already set" items. |
| Safari | `defaults` | 8 / 5 | Consumer-reachable only via `defaults` (needs Full Disk Access). Apple's new declarative `com.apple.configuration.safari.settings` requires a **supervised MDM enrollment**, so it cannot be used. |

## 4. New in the catalog from this pass

- **Look & feel (25):** custom launcher **icon**, launcher name, per-profile launchers, theme colour, dark UI, dark websites, vertical tabs, compact UI, bookmarks bar, home button, full URLs, menu bar, system title bar, tab previews, UI scale, scrollbars, reduced motion, new-tab page, home page, Firefox CSS snippets, Zen layout, ungoogled tab strip, Safari layout.
- **Tabs, windows & downloads (23):** what opens on start, no restore bubble, ask where to save, download folder, calmer download UI, PDF handling, close confirmation, keep window when closing the last tab, new-tab position, Ctrl+Tab order, pop-ups as tabs, middle click, backspace, Alt menu, Edge power features (gestures, split screen), autoplay, PiP button, spell-check languages, page languages, Firefox quality of life.
- **Hardening (25):** resistFingerprinting / FPP, WebGPU/WebGL off, JIT off, WebAssembly off, rare parsers off, strict HTTPS, mixed content, strict TLS, CRLite, strict pinning, sandbox enforcement (AppContainer, code integrity, legacy extension points), Edge enhanced security mode, proxy-leak protection, WebRTC off, DRM off, deny powerful APIs, site shortcuts, window manipulation, extension lockdown, always-private, no history, Brave forget-storage, ungoogled fingerprinting noise.
- **Privacy (+15):** small Google services, cloud translate, Edge online helpers, session store, disk traces, CSP reports, connectivity checks, OS geolocation, region lookup, visited links, containers, passkey attestation, hyperlink pings, Brave referrers, Safari.
- **Security (+4), performance (+5), telemetry (+2), promotions (+2), interface (+3), search (+2), extensions (+4).**
- **Presets:** new `hardened` (≈ LibreWolf defaults) and `fortress` (≈ arkenfox plus its optional hardening sections, plus Edge strict mode).

## 5. Findings that change the design

1. **Policy churn is real and measurable.** Running the new name check against the existing catalog found three dead policies (`AllowBrowsingWithCopilot`, `HistorySearchSettings`, Edge `AutomaticHttpsDefault`) and one wrong value (`DefaultBraveFingerprintingV2Setting` accepts 1/3, not 2). Fixed. `inventory.py check` belongs in CI, and the inventories should be refreshed weekly.
2. **Cosmetics need channels other than policies.** For Chromium, only the theme colour, bookmarks bar, home button and full URL are policies. Everything else needs `Preferences` (some keys are MAC-protected in `Secure Preferences` and get reset), `Local State` flags, or launcher switches. These channels were added as new mechanisms: `shortcut`, `flags` and `userchrome`.
3. **The icon change is a tool feature, not a browser setting.** No browser exposes it. The tool rewrites shortcuts / `.desktop` files / the macOS bundle icon and re-applies after updates. Bundled icons must be our own designs, never modified vendor logos.
4. **Shared `chromium` blocks also reach Edge.** Edge does not implement 24 of the Chromium policies used in shared blocks (e.g. `MetricsReportingEnabled`, `WebRtcIPHandling`). That is harmless because Edge ignores unknown policies, but the Edge-specific equivalents must be listed too. The check now warns about every case, and new Chrome-only policies (`BrowserThemeColor`, `ShowFullUrlsInAddressBar`, `ChromeVariations`…) go into `chrome:` / `brave:` blocks.
5. **LibreWolf is not copied blindly.** It disables Safe Browsing and auto-updates. `catalog/safety.yaml` forbids both, so `hardened` keeps them. It also turns OCSP off, which we copy because CRLite is turned on in its place.
6. **Settings shared between features.** Firefox object policies (`AIControls`, `FirefoxHome`, `UserMessaging`…) are written by several features. The validator now deep-merges them and reports real value clashes inside a preset. That found and fixed one clash (`trimHttps`). Features can declare `supersedes` (e.g. `hard.https-strict` replaces `security.https-only`).
7. **Launcher switches need a safety list.** `--no-sandbox`, `--disable-web-security` and similar can never be written (`forbidden_switches`, enforced in CI).

## 6. Not possible (by supported means)

| Wish | Why not |
|---|---|
| Chrome compact UI | Removed with the 2023 Refresh design; no pref or flag. |
| Custom new-tab URL in Firefox | Only possible via an extension (e.g. New Tab Override). |
| Chrome startup URLs / homepage / search engine on unmanaged Windows | Chrome ignores these policies outside managed environments; launcher/Preferences fallback still needs testing. |
| Most Safari settings | No public key list, sandboxed plist, MDM-only declarative config. |
| Removing WebRTC from Chromium | No switch; only the strictest `WebRtcIPHandling` value. |
| Opera, Vivaldi | Deferred to v2 (see BROWSERS.md). |

## 7. What makes it worth using over doing it yourself

What WinUtil does for Windows, this tool does for browsers:

- **One place for 16 browsers.** The same "disable AI" switch means 13 different policy/pref names across browsers.
- **Presets with honest risk labels.** Explanations and "may break" notes, so users don't have to read arkenfox's 900-line file.
- **Diff before apply and one-click revert.** Users can't do this when they hand-edit `user.js` or the registry.
- **Update-aware.** The name check plus weekly inventory refresh catch policies vendors remove. That breaks most DIY guides.
- **Things no guide covers in one place:** custom icons and per-profile launchers, ungoogled flags, safe userChrome snippets, Brave Shields defaults.

## 8. Refinement pass (same day)

Resolved 41 of the 62 open `verify` items from source code and the live store APIs:

- **Firefox alternative icons.** On Windows, `about:preferences#browserIcon` is backed by `browser.shell.customIcon.id` (`retro2004`, `retro2017`, `pride`, `minimal`, plus `kit`, `pixelated` and `momo`, which unlock only once Firefox is default and pinned). Firefox re-applies the icon to its own shortcuts at startup (`CustomIconManager.sys.mjs`), so the feature only has to set the pref. Added as `app.firefox-native-icon`.
- **Chromium Preferences keys**, from `chrome/common/pref_names.h`:
  - `browser.theme.color_scheme2` (0 system, 1 light, 2 dark)
  - `vertical_tabs.enabled` (Chrome has native vertical tabs)
  - `browser.hovercard.image_previews_enabled`
  - `intl.accept_languages`
- **Brave keys:**
  - `brave.tabs.vertical_tabs_enabled`
  - sponsored new-tab images: `brave.brave_ads.sponsored.enabled`
  - Brave's dark mode moved to `browser.theme.color_scheme2`
- **MAC-protected prefs.** The list comes from `chrome_pref_service_factory.cc`. Home page, home button, startup and search can only be set by policy, never via `Preferences` (see ARCHITECTURE).
- **Flags.** All 1,484 Chromium flags and all 52 ungoogled flags are now inventoried with type and choice order. Three catalog flag names were wrong (CamelCase feature names instead of flag names) and one did not exist; all fixed. `BrowserThemeColor` is generic Chromium code, so it also works in Chromium, ungoogled and Brave.
- **Policy values confirmed or corrected:**
  - Google Lens off is `LensOverlaySettings=1` + `LensRegionSearchEnabled=false`.
  - `AutofillAddressEnabled` is deprecated; replaced by `AutofillSettings` with Google's documented equivalent.
  - Firefox sync off is `identity.fxaccounts.enabled=false`.
  - The Brave hardening policy names exist in brave-core.
- **Removed `promo.bing-ads`.** The policy works only for school (EDU) tenants and forces SafeSearch to Strict.
- **`perf.edge-asset-delivery` is no longer in presets.** It also stops the ML model that Edge's scareware blocker needs, so it now conflicts with `security.edge-scam-protection`.
- **Smoothfox.** All four profiles are ported as exact pref sets.
- **Extension IDs.** Every ID was checked against the live Chrome update service, the Edge Add-ons API and the AMO API (`inventory.py check-extensions`). Consent-O-Matic has no Edge Add-ons listing, so Edge installs it from the Chrome Web Store.
- **Duplicate YAML keys.** The validator now rejects them; previously the last one silently won.

What can only be checked on real installs (21 items):

- install paths and policy support of the 10 forks;
- Edge's vertical-tabs key (Edge is closed source);
- 9 Safari keys, which need a Mac.

`tools/collect/collect-windows.ps1` collects the Windows part in one run.

## 9. Next steps

1. Run `tools/collect/collect-windows.ps1` on a Windows PC with the browsers installed and close the remaining `docs/VERIFY.md` items (21).
2. Weekly CI job that refreshes `research/` and runs `inventory.py check` + `check-extensions`.
3. Test the hardening presets on real sites (banking, Google Docs, Meet, Netflix) and record breakage per feature.
4. Start the Phase 1 CLI: Chrome, Edge, Brave and Firefox on Windows, using the `policies`, `prefs` and `shortcut` adapters first.

## Test install results (Windows 11, 2026-11-23)

Collected with `tools/collect/collect-windows.ps1` (before/after toggling Edge vertical tabs), sanitized, not committed.

- **Install dirs confirmed:** Chrome and the Gecko forks (Firefox, Developer Edition, LibreWolf, Waterfox, Floorp, Zen) are under `%ProgramFiles%`; Edge under `%ProgramFiles(x86)%`. Brave and Chromium (Hibbiki) are per-user installs in `%LOCALAPPDATA%`, so the exe has to be found via the registry (App Paths / uninstall key), not a fixed path. Policies still go to HKLM.
- **Profile roots confirmed:** `%APPDATA%\Mozilla\Firefox`, `%APPDATA%\librewolf`, `Waterfox`, `Floorp`, `zen`; Chromium family under `%LOCALAPPDATA%\<vendor>\User Data`. Chrome can have several profiles (Default, Profile 1..N), so the tool must let the user choose.
- **LibreWolf** ships its own `distribution\policies.json` - the tool must merge into it, never overwrite.
- **Existing policies:** HKCU `Policies\Google\Chrome` and `Policies\Microsoft\Edge` can already hold entries set by other software (here `LocalNetworkAccessAllowedForUrls`). The planner must merge and leave foreign values alone.
- **Edge vertical tabs:** `edge.vertical_tabs.opened` in `Default/Preferences` is the switch (true/false confirmed by an on/off diff; not MAC-protected). The tool should write it while Edge is closed.
- **Firefox family on one machine:** installers of Firefox, ESR and Nightly share profile root and `installs.ini`; installing ESR over Firefox replaced it. Do not install them side by side for testing.
