# Handoff: redesign Phase 2

For the next agent picking up this work. Read this first, then `plan.md` → "Phase 2 progress" (§14).

## Where things stand

- Branch `codex/redesign-plan`, not pushed. Phase 2 commits: `7dcba54` (shared tokens/strings, desktop shell, host), `be1e091` (Android navigation and integrations), `eb2cc7e` (ask before receiving, send later for text, lasting Activity), `870e7ef` (Send to, Android 17 local network, Android checks/unread/privacy), `dd129a8` (Show my code), `5c80f62` (global shortcut), `a25157a` (docs), `762fac6` and `4aa2957` (scanner and Media strings), `0f66241` (send later for files), `ed3a137` (Android text outside composition onto shared strings), then the commit that finished Phase 2's implementation items (see below).
- Every Phase 2 implementation item is done. The **gate** is not: step counts by observation, a usability round, manual screen-reader/keyboard passes, and runs on physical devices and an emulator. Nothing has been verified on a device, an emulator or with users.

## What the last Phase 2 commit added

- **One-tap add after a QR scan** (both platforms). `PairingRequest.fromCode` marks requests made from a scanned code. The scanner approves its own side in `connect_invitation` once the issuer acknowledges the secret over the identity pinned in the code; the device that showed the code asks "Add Pixel 9 (Android phone)? Not now / Add". Tests: `invitation_tests.rs` (only the scanner consents; revoking or replacing the code before the showing device answers ends it), `connection.test.tsx`, `InterfaceTest.aScannedCodeAsksOnceByNameWithoutAComparison`. The plan asks for a security review of this before release.
- **Desktop notification clicks and buttons** (`src-tauri/src/notify.rs`). Clicks open the device or pairing request via the existing `oneconnect://` navigation; file offers get Accept/Decline, links Open link. Windows uses `tauri-winrt-notification`'s in-process `on_activated`; Linux uses `notify-rust` D-Bus actions on a thread per notification. A click after OneConnect quit only launches it (no COM activator).
- **No tray host** (GNOME without AppIndicator): `host::tray_host_available` checks for `org.kde.StatusNotifierWatcher`; closing the window then shows a one-time "still running" notification, and Settings › About shows Quit (`quit_app` command, `allow-quit` permission).
- **File managers**: Nemo action, Thunar Send To entry and a Nautilus Python extension in `src-tauri/linux/`, installed by the deb and rpm bundles next to the Dolphin menu.
- **Linux Secret Service** (`crates/core/src/keyring.rs`): `identity.key` is sealed with ChaCha20-Poly1305 under a random key kept in the Secret Service; plain keys migrate on start; no Secret Service keeps the private file.
- **Android**: Pause connections Quick Settings tile (`PauseTileService` in `DeviceShortcuts.kt`; resuming opens the app with `MainActivity.RESUME`), target/compile SDK 37 (CI installs `platforms;android-37.0`), every Kotlin file checked for hard-coded text.
- **Automated WCAG checks**: `apps/desktop/src/accessibility.test.tsx` runs axe-core over the five main screens.

## Not done, on purpose or for lack of a device

- `NavigationSuiteScaffold`/`ListDetailPaneScaffold` were not adopted: the hand-built breakpoints behave the same and the swap could not be checked without an emulator.
- The Linux-only code (keyring, notify-rust actions, tray detection) was type-checked and clippy-checked on Windows by temporarily widening its `cfg`, not built or run on Linux. Check it on GNOME and KDE.
- Windows toast clicks were not clicked by hand; the Pause tile, the SDK 37 permission flow and Tailscale ranges need an Android 17 device.

## How to work in this repo (learned the hard way)

- Shared text and colours: edit `packages/strings/en.json` / `packages/design-tokens/tokens.json`, then run `node scripts/generate-shared.mjs`. No `=0` plural branches (Android can't express them). Desktop TSX must use `t()`. On Android every Kotlin file is checked: composables use `stringResource`, other code returns `UiText` (`UiText.kt`) or resolves resources; mark a deliberate literal `// not interface text`. Host Rust strings come from keys under `notify.`, `tray.` and a few others (`HOST_PREFIXES`).
- Android Gradle needs JDK 21: `JAVA_HOME="/c/Program Files/Microsoft/jdk-21.0.12.101-hotspot" ANDROID_HOME="$LOCALAPPDATA/Android/Sdk" ./gradlew.bat :app:testDebugUnitTest :app:compileDebugAndroidTestKotlin :app:lintDebug --offline`. `assembleDebug` needs native libs that aren't built locally. Lint rejects `LocalContext.current.getString` in composables; hoist `stringResource` instead.
- Long inline Python heredocs in the Bash tool sometimes fail to parse; write edit scripts to the scratchpad and run them by path.
- The desktop host (`apps/desktop/src-tauri`) is excluded from CI clippy but included in `cargo fmt --check`; `src/strings.rs` is generated and marked `#[rustfmt::skip]`. If a dev build of the app is running, its daemon locks `target/debug`; build with `CARGO_TARGET_DIR=target/phase2`.
- To view the desktop UI without Tauri, a fixture page that fakes `window.__TAURI_INTERNALS__` works (see git history; not committed).
- `sync_tests::a_goodbye_shows_why_a_device_left_within_a_second` and `permissions_tests::late_acceptance_and_success_after_cancellation_do_not_break_other_jobs` can fail under heavy CPU load; they pass on their own.
