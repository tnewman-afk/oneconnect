# Handoff: finishing redesign Phase 2

For the next agent picking up this work. Read this first, then `plan.md` → "Phase 2 progress" (§14).

## Where things stand

- Branch `codex/redesign-plan`, not pushed. Phase 2 commits so far: `7dcba54` (shared tokens/strings, desktop shell, host), `be1e091` (Android navigation and integrations), `eb2cc7e` (ask before receiving, send later for text, lasting Activity), plus any later commits named "Redesign Phase 2: …".
- All checks passed at `eb2cc7e`: `cargo fmt/clippy/test`, desktop `npm run build` + `vitest` (122 tests), Android `testDebugUnitTest`, `compileDebugAndroidTestKotlin`, `lintDebug`, `node scripts/generate-shared.mjs --check`, `node --test scripts/fixture-ipc.test.mjs`.
- Nothing has been verified on physical devices, an emulator or with users.

## Remaining Phase 2 items (tick them off here as they land)

- [ ] Android: move the older screens onto `stringResource`. Done: `ScanCodeDialog.kt` (now in `ANDROID_MIGRATED`). Still hard-coded: the Settings page (`SettingsPage` in `OneConnectScreen.kt`: "Connections", "Appearance", "Notifications", switch titles and descriptions), `DevicePages.kt` (LibraryPage, MediaPage), `PairingFlow.kt` failure text, `ConnectionRepository.kt` notices/errors, `Models.kt` `Peer.status`/`seenAgo` (have unit tests; desktop equivalents use `status.*` strings). Add each file to `ANDROID_MIGRATED` once clean.
- [x] Android: unread counts on device cards, Connection help and Privacy overview in Settings.
- [x] Android: "Show my code" (`ShowCodeDialog.kt`; bridge `createInvitation`/`revokeInvitation` return only drawing modules and an ID). The scanning device still goes through the code check; the plan's one-tap "Add Pixel 9?" after a QR scan is not built on either platform.
- [x] Android 17 local-network permission flow (`LocalNetworkAccess.kt`; only active once target SDK is 37).
- [x] Desktop: file-manager "Send to": `oneconnect-desktop --send <files>` (Windows SendTo shortcut from `windows/hooks.nsh`, Dolphin service menu in `src-tauri/linux/`), then a device picker. Nautilus/Nemo/Thunar actions not added.
- [x] Desktop: opt-in global shortcut Ctrl+Alt+V sends the clipboard (Settings › Shortcuts). [ ] Opening the right screen from a notification click is NOT done: tauri-plugin-notification has no click/action callbacks on desktop; would need a WinRT toast activator (Windows) and a D-Bus ActionInvoked listener (Linux).
- [ ] Engine: send later for files (today only text/links/clipboard queue for offline devices; see `crates/core/src/offers.rs`).
- [ ] Update `plan.md` Phase 2 progress and `docs/FEATURES.md` from verified results only.

## How to work in this repo (learned the hard way)

- Shared text and colours: edit `packages/strings/en.json` / `packages/design-tokens/tokens.json`, then run `node scripts/generate-shared.mjs`. No `=0` plural branches (Android can't express them). Desktop TSX must use `t()`; CI rejects hard-coded text and raw hex colours.
- Android Gradle needs JDK 21: `JAVA_HOME="/c/Program Files/Microsoft/jdk-21.0.12.101-hotspot" ANDROID_HOME="$LOCALAPPDATA/Android/Sdk" ./gradlew.bat :app:testDebugUnitTest :app:compileDebugAndroidTestKotlin :app:lintDebug --offline`. `assembleDebug` needs native libs that aren't built locally. Lint rejects `LocalContext.current.getString` in composables; hoist `stringResource` instead.
- Long inline Python heredocs in the Bash tool sometimes fail to parse; write edit scripts to the scratchpad and run them by path.
- The desktop host (`apps/desktop/src-tauri`) is excluded from CI clippy but included in `cargo fmt --check`; `src/strings.rs` is generated and marked `#[rustfmt::skip]`.
- To view the desktop UI without Tauri, a fixture page that fakes `window.__TAURI_INTERNALS__` works (see git history of this session; not committed).
- `sync_tests::a_goodbye_shows_why_a_device_left_within_a_second` can fail under heavy CPU load (1 s budget); it passes on its own.
