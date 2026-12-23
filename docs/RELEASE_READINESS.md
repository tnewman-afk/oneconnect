# Release review, December 2026

What was checked on branch `production-ready`, what was found, and what still stands between this build and a public release. All checks ran locally: GitHub Actions doesn't start until the account's billing problem is fixed. Older results are in [VALIDATION.md](VALIDATION.md).

## Fixed in this review

| Problem | Effect | Fix |
| --- | --- | --- |
| Forgetting a device or declining a request closed the connection before the message was written | The other device still believed it was paired, dialed back, and both showed a pairing request again | The message is delivered before closing; an automatic connection that finds the pairing gone drops it silently |
| A dropped link waited for the next scheduled attempt | Up to 30 seconds offline although both devices were up | Dialed again at once |
| Until a returning device had listed its features, a send waiting for it was taken for one that can't resume | A file or folder waiting for an offline device could fail for good when it came back and both sides connected at once | Known features are kept while links settle, and a waiting send starts once they are known |
| With Wi-Fi and Bluetooth both up, a device that hadn't yet noticed lost Wi-Fi refused the other's first message on Bluetooth and closed it | The device went offline instead of switching over | Either of a device's two links is accepted |
| The first device to finish pairing could introduce itself before the other had recorded its own approval | A pairing occasionally failed for no visible reason | The second device finishes too |
| A link ended in the moment it started kept running | Bluetooth stayed connected after being switched off | An ended link stays ended |
| The retry pause was counted from the start of a dial | An address that never answers takes 20 seconds to give up, so most of each 30 second pause was already spent and the retry loop kept waking meanwhile | Counted from the end; phones slow down to every 5 minutes, and still dial at once when the network changes or the device announces itself |
| The phone looked for shared photos, status and folders on 1, 5 and 30 second timers | Battery use with nothing happening | Android reports the changes |
| HyperOS ends an app that is swiped away | The phone went offline until OneConnect was opened | With Shizuku, the connection starts again within seconds, except after it was turned off |
| Phone and computer both pinged every 15 seconds; battery and status were read on timers for nobody; Bluetooth was retried every 10 seconds while switched off | Idle wake-ups | The phone mostly answers, reads only what a connected device may see, and waits for Bluetooth. Idle wake-ups 173 to 81 a minute, messages 33 to 10 |
| Pausing left the app's process, notification listener and helper running, and opening the app resumed it | Battery use while not wanted | Off ends everything until the person turns it on; one tile does both |
| Multicast lock held all the time | Wi-Fi kept awake | Held only with the screen on and a device missing |
| Android native build script copied the engine from the wrong folder when `CARGO_TARGET_DIR` was set | An app could ship with an old engine | Both scripts follow the setting |
| PC typing didn't reach a phone with a hardware keyboard attached | Text was lost | The OneConnect keyboard stays available |
| Add device opened half-way on small screens | Choices cut off | Opens fully |
| One failing item stopped the rest of a phone's background work | Later messages and files went unannounced | Failures are isolated |

New in this build: first-run setup with [Shizuku](SHIZUKU.md), and one neutral [interface](DESIGN.md) for both apps.

## Checks

| Area | Result |
| --- | --- |
| Engine, service and command line on Windows | Formatting, strict Clippy and all tests pass (132 engine, 26 service, 26 others) |
| The same on Linux (Ubuntu in WSL) | All pass (129 engine, 25 service, 26 others) |
| Links changing under load, Linux | 320 runs of the Bluetooth and hand-over tests, ten at a time, without a failure. The engine before this review failed 79 of 480 |
| Desktop interface | Type check, 176 tests, production build |
| Shared colours and strings | Generated files match; no hard-coded colours or text |
| Android unit tests and lint | All tests and lint pass |
| Android interface, API 36 emulator | 32 tests pass on the final engine, including accessibility checks in both themes |
| Shizuku, API 36 emulator, minified release | First start to fully set up in two taps. Copying in another app reached the PC in 0.3 s; the keyboard switched, typed and gave itself back; the PC locked the phone. Opening links was tested on the debug build. Run before the last engine fixes above |
| Windows installer | Built, then installed over the October version on one Windows 11 PC: opens from Start search, service listening, identity and pairing kept. 32 native tests pass |

## Still open

- **Real phones.** Everything on Android ran on an API 36 emulator. The HyperOS/MIUI autostart and battery commands, other makers' settings screens, Bluetooth between devices, real calls and messages, and battery use over a day have not been tried on hardware.
- **Independent review** of guest transfers, QR enrollment, remote control and the Shizuku helper.
- **Signing.** The Windows installer isn't code signed, so SmartScreen warns about it. The Android release needs a release key.
- **Continuous integration** is blocked by billing.
- **The Linux desktop app** was not built in this review; only its engine, service and command line were tested.
- The picker queue on Android is still tied to the running app.
- From October, still open: fuzzing, dependency and SBOM review, storage quotas, key rotation and recovery.
