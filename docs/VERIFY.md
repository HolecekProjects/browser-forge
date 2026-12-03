# Open research items

> Generated from every `verify:` note in `catalog/`. Each item must be tested on a real install before the feature is marked done.

## Unverified browsers

- [ ] **ungoogled-chromium** – paths and policy support
- [ ] **Firefox ESR** – paths and policy support
- [ ] **Firefox Nightly** – paths and policy support
- [ ] **GNU IceCat** – paths and policy support
- [ ] **Safari** – paths and policy support

## Notes from the test install

- [ ] **Firefox ESR** – shares its install folder, layout and `policies.json` location with Firefox. Not verified on a real install.
- [ ] **ungoogled-chromium** – shares the policy paths with Chromium; only the flags differ. Not verified on a real install.
- [ ] **Waterfox – `distribution` after an update** – Browser Forge creates `distribution/policies.json` (and the `distribution` folder) in the install directory. Whether an update of Waterfox keeps them is not verified: after the next update check that the file is still there and `about:policies` lists the policies. Also open: that `about:policies` shows the written policies as active, and that the `user.js` block survives Waterfox restarts (Betterfox reports Waterfox sometimes resetting prefs).
- [ ] **Shortcuts: icon refresh** – a changed `IconLocation` is read by Windows when the shortcut is shown; whether Explorer shows it at once for a taskbar pin or needs an Explorer restart / sign-out (icon cache) is not verified.
- [ ] **Shortcuts: Windows 11 Start pins** – pins on the Start menu are not `.lnk` files; whether they follow a changed Start menu shortcut is not verified.
- [ ] **Shortcuts: launchers and the taskbar** – launchers keep the AppUserModelID of the shortcut they were copied from. Whether a profile launcher is grouped with the main window on the taskbar (Firefox family) or gets its own button is not verified.
- [ ] **Shortcuts: updates** – whether a browser update or reinstall recreates its shortcuts (and so loses the custom icon) is not verified; `apply` is safe to run again.
- Both are left out of `tools/collect/install-test-browsers.ps1`: their winget packages install into the same folder as Firefox and Chromium and conflict with them (ESR overwrites Firefox; the ungoogled installer exits with code 4 because a newer Chromium is already there).

## Features

- [ ] `look.safari-layout` (safari) – Keys from community dotfiles; confirm on current macOS (sandboxed container plist, needs Full Disk Access).
- [ ] `behave.startup` (safari) – Key name and whether Safari still reads it.
- [ ] `behave.autoplay` (safari) – Safari autoplay is per-site (WebKit setting); look for a global key.
- [ ] `hard.fpp` (safari.defaults) – Key for 'Use advanced tracking and fingerprinting protection: in all browsing' (default on since macOS 26).
- [ ] `ui.safari-full-url` (safari) – Keys from community dotfiles; need Full Disk Access.
- [ ] `privacy.tracking-protection-strict` (safari) – Key for 'Advanced Tracking and Fingerprinting Protection: in all browsing'.
- [ ] `privacy.search-suggestions` (safari) – Key names from community dotfiles; test on current macOS.
- [ ] `privacy.safari` (safari) – Keys for 'Hide IP address from trackers' and 'Advanced tracking and fingerprinting protection'.
- [ ] `search.default-engine` (safari.defaults) – Safari only allows a fixed list (Google, Bing, Yahoo, DuckDuckGo, Ecosia). Key: SearchProviderShortName?

## Extensions

