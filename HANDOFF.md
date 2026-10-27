# Handoff: finishing redesign Phase 2

For the next agent picking up this work. Read this first, then `plan.md` → "Phase 2 progress" (§14).

## Where things stand

- Branch `codex/redesign-plan`, not pushed. Phase 2 commits so far: `7dcba54` (shared tokens/strings, desktop shell, host), `be1e091` (Android navigation and integrations), `eb2cc7e` (ask before receiving, send later for text, lasting Activity), then `870e7ef` (Send to, Android 17 local network, Android checks/unread/privacy), `dd129a8` (Show my code), `5c80f62` (global shortcut), `a25157a` (docs), `762fac6` (scanner strings).
- Claude's latest commit is `4aa2957` (Media page strings). The working tree now adds send later for files on both platforms, offline share-sheet/Direct Share routing, and Settings/Library shared strings. See `docs/VALIDATION.md` for checks on this continuation.
- Nothing has been verified on physical devices, an emulator or with users.

## Remaining Phase 2 items (tick them off here as they land)

- [x] Android: move text onto shared resources. Compose screens are in `ANDROID_MIGRATED`. Code outside composition now returns `UiText` (`UiText.kt`: a resource id with arguments, a plural, joined parts, or the engine's raw words), resolved with `text()` in Compose or `resolve(resources)` elsewhere; `ensure(...)`/`UiTextException` replace `require` messages, and `Throwable.toUiText(fallback)` prefers our words, then the engine's. `Models.kt`, `PairingFlow.kt`, `OutgoingFileQueue.kt`, `ConnectionRepository.kt`, `QrDecoder.kt` and `ActivityNotifications.kt` are in `ANDROID_PLAIN`, which rejects any sentence-like literal unless the line says `// not interface text`. Queue receipts now use the desktop batch words ("1 delivered · 1 failed · 1 remaining"). Not yet checked: `MainActivity.kt` toasts, `ReceivedFiles.kt`, `ConnectionService.kt`/`DeviceShortcuts.kt`/`BatteryObserver.kt` labels and `DeviceIdentityVault.kt`/`StopReply.kt` exception text.
- [x] Android: unread counts on device cards, Connection help and Privacy overview in Settings.
- [x] Android: "Show my code" (`ShowCodeDialog.kt`; bridge `createInvitation`/`revokeInvitation` return only drawing modules and an ID). The scanning device still goes through the code check; the plan's one-tap "Add Pixel 9?" after a QR scan is not built on either platform.
- [x] Android 17 local-network permission flow (`LocalNetworkAccess.kt`; only active once target SDK is 37).
- [x] Desktop: file-manager "Send to": `oneconnect-desktop --send <files>` (Windows SendTo shortcut from `windows/hooks.nsh`, Dolphin service menu in `src-tauri/linux/`), then a device picker. Nautilus/Nemo/Thunar actions not added.
- [x] Desktop: opt-in global shortcut Ctrl+Alt+V sends the clipboard (Settings › Shortcuts). [ ] Opening the right screen from a notification click is NOT done: tauri-plugin-notification has no click/action callbacks on desktop; would need a WinRT toast activator (Windows) and a D-Bus ActionInvoked listener (Linux).
- [x] Send later for files, within the current app session. Desktop native selections/drops/Send to/tray and Android SAF/share-sheet/Direct Share selections accept offline paired devices. The queues wait before reading/staging the next source, send on reconnect, and expire all unsent items seven days after selection. Android retains available SAF read grants and releases only grants acquired for that selection on completion/cancellation. Unpairing or stopping the service ends the queue; an uncertain dispatched transfer is never automatically retried. UI explains waiting, expiry and clearing on process exit; cancellation stays available. Tests cover reconnect, expiry, trust loss, idle polling and cancellation before dispatch. Provider/lifecycle tests on a device remain; queues do not survive process exit/reboot.
- [x] `plan.md` Phase 2 progress and `docs/FEATURES.md` updated through commit `a25157a` (keep them current as items land).

## How to work in this repo (learned the hard way)

- Shared text and colours: edit `packages/strings/en.json` / `packages/design-tokens/tokens.json`, then run `node scripts/generate-shared.mjs`. No `=0` plural branches (Android can't express them). Desktop TSX must use `t()`; CI rejects hard-coded text and raw hex colours.
- Android Gradle needs JDK 21: `JAVA_HOME="/c/Program Files/Microsoft/jdk-21.0.12.101-hotspot" ANDROID_HOME="$LOCALAPPDATA/Android/Sdk" ./gradlew.bat :app:testDebugUnitTest :app:compileDebugAndroidTestKotlin :app:lintDebug --offline`. `assembleDebug` needs native libs that aren't built locally. Lint rejects `LocalContext.current.getString` in composables; hoist `stringResource` instead.
- Long inline Python heredocs in the Bash tool sometimes fail to parse; write edit scripts to the scratchpad and run them by path.
- The desktop host (`apps/desktop/src-tauri`) is excluded from CI clippy but included in `cargo fmt --check`; `src/strings.rs` is generated and marked `#[rustfmt::skip]`.
- To view the desktop UI without Tauri, a fixture page that fakes `window.__TAURI_INTERNALS__` works (see git history of this session; not committed).
- `sync_tests::a_goodbye_shows_why_a_device_left_within_a_second` can fail under heavy CPU load (1 s budget); it passes on its own.
