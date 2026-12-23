# OneConnect implementation proposal

Prepared 11 October 2026. **Option A accepted; implementation started on `codex/foundation`.** This document preserves the full release plan. The [feature ledger](FEATURES.md), [implemented architecture](ARCHITECTURE.md) and [validation record](VALIDATION.md) describe what the alpha actually does and which milestone gates remain open.

## Product outcome

Build a polished, efficient device hub for Windows, Linux and Android, supporting PC-to-PC, PC-to-phone and phone-to-phone connections. Local use should work without an account. Pairing, permissions and connection failures should be understandable to a consumer. Apple platforms are outside this scope.

The full release goal is KDE Connect feature coverage wherever the operating system permits it, plus reliable transfers, a fast photo browser, device groups, selective backup and secure connections across networks. Maintain a feature ledger with a source reference, platform support, permission requirements and an acceptance test for each feature. A restricted or unimplemented feature must retain that status in the ledger.

“Best” is an ambition to validate through comparative testing. At each milestone, refresh the competitor review, run the same representative tasks, record where another tool performs better, and prioritize improvements against those results.

## Architecture options

| Option | Stack | Why choose it | Main tradeoff |
| --- | --- | --- | --- |
| A — recommended | Shared Rust engine; Tauri 2 + React/TypeScript desktop; Kotlin + Jetpack Compose Android | Strong Android lifecycle and system API access; a small independent desktop background engine; flexible modern desktop interface | Two UI implementations and native integration work |
| B | Shared Rust engine; Flutter UI across Windows, Linux and Android | Maximum UI reuse and a consistent rendering/design system | Native Kotlin/platform adapters remain necessary; measure runtime overhead and desktop integration quality |
| C | Rust engine and Slint UI across the targets | Mostly Rust with a direct rendering approach | More Android integration and consumer accessibility validation before commitment |

These are engineering recommendations, not measured performance rankings. [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/), [Flutter platform integration](https://docs.flutter.dev/platform-integration), [Flutter Rust Bridge](https://cjycode.com/flutter_rust_bridge/), and [Slint mobile support](https://docs.slint.dev/latest/docs/slint/guide/platforms/mobile/) establish the relevant platform paths.

Recommend A because Android services, notifications, storage permissions and screen-sharing lifecycles are central to this product. Share networking, trust and data behavior in Rust; share visual tokens and terminology across the two presentation layers. Reconsider the UI choice at the early prototype gate if measurements or integration tests disprove the recommendation.

## Recommended system design

```mermaid
flowchart TB
  D[Windows / Linux desktop UI\nTauri + React] --> I[Same-user IPC]
  I --> S[Per-user Rust background process]
  A[Android Compose UI] --> K[Kotlin services and providers]
  K --> F[UniFFI / JNI]
  F --> C[Shared Rust engine]
  S --> C
  C --> P[Pairing, peer permissions, feature modules]
  P --> T[Transport abstraction]
  T --> L[Direct local connection]
  T --> V[Existing Tailscale connection]
  T --> R[Built-in remote direct / encrypted relay]
```

- Rust owns identities, pairing, authenticated connections, capability negotiation, queues, transfer recovery, conflict rules and persisted state. Candidate foundations: Tokio, rustls, QUIC, versioned Protobuf control messages and SQLite. Pin dependency versions after a build/security check.
- Files and media use bounded binary streams. They do not pass through the UI as base64 strings. Rust handles hashing, cancellation, backpressure and retries. Avoid repeated copying at FFI boundaries; use explicit file-descriptor ownership for Android content streams.
- Windows/Linux run a per-user background process, with the UI opened on demand. Closing the window releases UI resources while permitted connections continue. Windows IPC uses an access-controlled named pipe; Linux uses a same-user Unix socket. Normal clipboard/media access runs in the interactive user session.
- Android Kotlin owns its service lifecycle, notification listener, permissions, share intents, MediaStore/SAF and MediaProjection. Rust runs inside the service process through [UniFFI](https://mozilla.github.io/uniffi-rs/latest/). Job cancellation and native-object lifetimes are explicit.
- Windows providers use clipboard events, media session APIs, notifications and supported capture/input APIs. Linux providers use D-Bus/MPRIS, desktop portals, PipeWire and compositor-specific adapters where necessary.
- Feature modules have a narrow provider interface and explicit capabilities. Begin with built-in modules; design extensibility without downloading executable third-party plugins in the first release.
- Desktop UI loads packaged local assets with a strict CSP and narrowly scoped [Tauri capabilities](https://v2.tauri.app/security/capabilities/). Peer-supplied content cannot invoke arbitrary privileged UI commands.

### Proposed repository structure

```text
apps/desktop/                 Tauri host and React interface
apps/android/                 Compose app, services and Android providers
crates/core/                  Shared state, events, configuration
crates/protocol/              Versioned messages and capability negotiation
crates/security/              Pairing, identities, peer grants
crates/transport/             Local and remote transport implementations
crates/transfers/             Streaming, manifests, resume and verification
crates/features/              Clipboard, media, photos, notification modules
crates/platform-windows/      Windows providers
crates/platform-linux/        Linux providers
crates/android-ffi/           Generated Kotlin-facing interface
crates/daemon/                Per-user desktop process
crates/cli/                   Diagnostics and automation entry point
packages/design-tokens/       Shared colors, spacing, typography and icons
services/relay/               Remote infrastructure configuration, if selected
docs/                         Architecture, parity, protocol, competitor reports
tests/                        Cross-device, fault, security and benchmark scenarios
.github/workflows/            Checks, builds and release workflows
```

## Interface and experience

(Replaced in December 2026 by the neutral look in [DESIGN.md](DESIGN.md).) The accepted visual direction was charcoal/light surfaces, mint and lime accents, strong typography and generous spacing, with animated device artwork, spring feedback, page/modal transitions and live progress. Product copy must use plain English without AI slogans or jargon. Support light/dark themes, compact desktop density, keyboard navigation, screen readers, high contrast and reduced motion from the foundation. See [DESIGN.md](DESIGN.md) for the implemented design.

Desktop navigation: Devices, Files, Photos, Clipboard, Notifications and Activity, with Settings secondary. A device page shows connection health and the actions available now. Android uses a simpler bottom navigation and prominent Send/Receive actions. Both use the same names, icons and permission explanations.

- First run: name device, find nearby peers or scan QR, verify pairing, then grant only the features the user enables.
- Pairing requires no account for local use. A verified comparison flow supports devices without cameras.
- Permission requests appear when enabling a feature, with a concrete explanation and a recovery path after denial.
- File transfer supports drag-and-drop, share sheets, folder selection, progress, pause/resume and conflict choices.
- Photos use a paged virtual grid, lazy thumbnails and a bounded cache. Make the difference between cached previews and downloaded originals clear.
- Connection health explains network permission denial, firewall blocks, isolated Wi-Fi, offline devices and direct versus relay paths. Diagnostics redact clipboard data, notification bodies and sensitive filenames by default.

## Feature scope

### KDE Connect parity

Implement the complete audited upstream feature ledger, grouped into these user outcomes:

| Area | Coverage |
| --- | --- |
| Sharing | Files, folders, text, URLs, clipboard and remote file browsing |
| Device status | Battery/charging, network/connectivity status, ping, find-device and lock |
| Notifications and messages | Notification mirroring, dismissal/actions/replies, SMS and contact integration, call events |
| Media | Playback control, album art, volume, pause/mute during calls |
| Input | Trackpad/keyboard remote, presentation remote, drawing tablet, cross-edge mouse/keyboard sharing |
| Desktop actions | User-approved command shortcuts, screen-saver inhibition, shell/browser integration and CLI |
| Display | Virtual-monitor functionality through a suitable native/RDP adapter |

The ledger must distinguish send/receive direction and platform capabilities. For example, sending phone call events and receiving them on a desktop are different acceptance tests. Freeze audited upstream commits and update the ledger when upstream adds features. [KDE Connect feature overview](https://kdeconnect.kde.org/) and [application documentation](https://apps.kde.org/kdeconnect/) provide the public baseline; source inventories provide the exhaustive baseline.

### Additions

1. Reliable transfer queue: resumable chunks, integrity checks, safe staging, disk-space checks, cancellation, directories, multiple destinations and useful history.
2. Photo/video browsing: incremental indexing, albums, search by metadata, previews and explicit original downloads.
3. Selective one-way photo backup, followed by two-way folder sync with conflict copies, deletion safeguards and version history.
4. Device groups and per-feature routing, including simultaneous PC-to-PC and phone-to-phone use.
5. Optional clipboard history with limits/expiry, pause controls, loop prevention and respect for sensitive-content hints. Password detection is not a reliable security boundary.
6. Built-in secure remote connectivity with direct paths and relay fallback, plus support for existing Tailscale installations.
7. Session-based screen viewing/control, with visible active-session indicators, a stop action and per-peer grants.
8. Browser extension, CLI and user-authored automations once the core is reliable.

Full cellular call audio, remote cameras and turning a phone into a webcam are later feasibility candidates. Treat them as separate projects with platform, privacy and codec checks rather than assuming that screen sharing supplies them automatically.

## Pairing and security

- Each installation has a durable cryptographic identity. Use established TLS/QUIC implementations and reviewed pairing constructions. Bind transport endpoints to the trusted app identity; a network address or VPN membership does not grant trust.
- QR enrollment binds the identity fingerprint to an expiring, one-use enrollment token. A manual flow verifies a handshake-bound comparison on both devices. Short codes locate a pairing request; they do not replace cryptographic authentication. Rate-limit attempts and reject replayed or expired invitations.
- Paired devices receive individually revocable feature grants. File receive, clipboard, notifications, command execution, photo library access and screen control are separate permissions. Enabling remote connectivity does not automatically enable remote commands or control.
- Store secrets using OS-backed protection: Windows DPAPI/Credential facilities, Linux Secret Service where available, and Android Keystore-backed wrapping. Verify fallback behavior and lock-state behavior. Do not assume every OS keystore directly supports the transport's identity algorithm.
- Remote commands select locally configured command IDs and validated arguments. Peer input must not become unchecked shell code.
- Limit message sizes, concurrent jobs, transfer quotas and pending invitations. Validate relative paths, prevent traversal/symlink escapes, write to staging and verify before finalizing. Avoid silent overwrites.
- Use forward-secret encrypted sessions, downgrade resistance, explicit protocol versions and authorization at every feature boundary. Fuzz parsers and test unknown/unauthorized peers as well as happy paths.
- Offer clear local revocation and re-pairing after key loss. No hosted service should need access to device private keys.
- Keep telemetry off by default. Retained clipboard and notification content needs explicit retention settings and suitable at-rest protection.

### Network progression

1. **LAN first:** local discovery, direct encrypted sessions and explicit-address fallback. Diagnostics must handle blocked multicast and Wi-Fi client isolation.
2. **Existing Tailscale:** allow a paired peer's tailnet address/MagicDNS endpoint. Discovery needs an explicit endpoint or optional integration because LAN multicast is not an assumed tailnet mechanism. Keep app authentication and feature grants. [Tailscale direct and relay connections are encrypted](https://tailscale.com/docs/reference/connection-types).
3. **Integrated remote access:** evaluate Iroh against a direct QUIC plus rendezvous/relay implementation. Prefer a maintained transport over creating cryptography or a general-purpose VPN. Gate selection on Android lifecycle/battery tests, restricted-network tests, authorization review, license checks and operational cost. If using `iroh-blobs`, require a supported version containing the [8 October 2026 authorization fix](https://www.iroh.computer/blog/iroh-blobs-push-fix), plus our own operation grants and quotas.
4. **Production remote infrastructure:** self-hostable rendezvous/relay configuration, opt-in remote enrollment, expiring invitations, abuse limits, metadata retention rules and monitoring. Relays may observe connection metadata even when payloads are encrypted. [Iroh security documentation](https://docs.iroh.computer/deployment/security-privacy).

Remote access can work without a OneConnect account through deliberate device invitations; a future account can simplify discovery/recovery without replacing device-level authorization. Hosted relay service operation has an ongoing bandwidth/availability cost and needs an explicit service owner before a public rollout.

## Platform realities

| Platform issue | Product response |
| --- | --- |
| Android 10+ restricts normal background clipboard reads | Provide foreground Send Clipboard, share-sheet and shortcut flows; describe automatic behavior precisely. [Clipboard restriction](https://source.android.com/docs/whatsnew/android-10-release) |
| Android services face lifecycle and battery limits | Correct connected-device/media service types, adaptive connections, reconnect/backoff and a visible connection mode. Test multiple manufacturers. [Foreground service types](https://developer.android.com/develop/background-work/services/fgs/service-types) |
| Current Android local-network protections | Request the appropriate permission when required or use system-mediated discovery; handle refusal. [Local network permission](https://developer.android.com/privacy-and-security/local-network-permission) |
| Android file/photo access is grant-based | Use MediaStore, Photo Picker and SAF URI streams; selected files and a granted full gallery are separate modes. [MediaStore](https://developer.android.com/training/data-storage/shared/media), [SAF](https://developer.android.com/training/data-storage/shared/documents-files) |
| Android screen capture requires session consent | MediaProjection consent flow and visible active-session state. Input control is an optional separately enabled capability. [MediaProjection](https://developer.android.com/media/grow/media-projection), [Accessibility policy](https://support.google.com/googleplay/android-developer/answer/10964491) |
| SMS/call-log access needs Play review | Apply under the documented cross-device exception; keep fallback behavior and distinguish APK functionality from store approval. [Google Play permission policy](https://support.google.com/googleplay/android-developer/answer/10208820?hl=en-GB) |
| Sensitive Android notifications may be redacted | Respect system redaction and show what can be mirrored. [Android behavior changes](https://developer.android.com/about/versions/15/behavior-changes-all) |
| Wayland differs by compositor and portal backend | Probe capabilities; test KDE and GNOME explicitly; use portals/PipeWire/EIS for capture/control. Background clipboard needs a separate validated integration. [RemoteDesktop portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html) |
| Windows input/notification capabilities have boundaries | Prototype packaged notification access early; expose higher-integrity input limitations. [SendInput](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput), [notification listener](https://learn.microsoft.com/en-us/windows/apps/develop/notifications/app-notifications/notification-listener) |

Initial support proposal: Windows 11 x64; Linux x64 on a named Ubuntu LTS baseline plus supported Fedora/KDE/GNOME test configurations; Android 10+ arm64 with current target SDK, and x86_64 emulator coverage. Validate minimum versions at milestone 0. Add desktop ARM64 and Android ARMv7 after the first matrix passes. Support claims must name tested distributions and compositor versions.

## Competitive development loop

| Reference | Useful standard to match or improve | Evidence |
| --- | --- | --- |
| KDE Connect / GSConnect | Feature breadth and Linux shell integration | [KDE](https://kdeconnect.kde.org/), [GSConnect](https://github.com/GSConnect/gnome-shell-extension-gsconnect) |
| LocalSend | Account-free transfer simplicity and discovery failure guidance | [Official repository](https://github.com/localsend/localsend) |
| Phone Link | Convenient notifications/messages/photos; examine device-specific restrictions | [Microsoft setup documentation](https://support.microsoft.com/en-us/windows/apps/phonelink/phone-link-requirements-and-setup) |
| Syncthing | Sync correctness, conflict handling and interrupted/network-changing sessions | [Official project](https://syncthing.net/), [relay behavior](https://docs.syncthing.net/users/relaying.html) |
| scrcpy | Screen/input responsiveness and optional advanced USB/ADB operation | [Official project](https://github.com/Genymobile/scrcpy) |
| AirDroid / RustDesk | Remote setup, session controls and self-hosting approaches | [AirDroid](https://www.airdroid.com/personal/), [RustDesk Android](https://rustdesk.com/docs/en/client/android/) |
| Join | Device routing, browser integration and user-defined automation | [Official product](https://joaoapps.com/join/) |

KDE Connect already supports VPN use; secure off-network connections alone are not a new category. The opportunity is the combined consumer experience, reliability, transparent permissions and integrated network setup. Benchmarks should use the same devices, OS versions, network and datasets and distinguish advertised claims from measured results.

Reuse mature subsystems when they pass integration, maintenance and license checks. A scrcpy adapter can supply an optional advanced ADB mode. Sync and remote desktop need their own feasibility gates; existing libraries are candidates, not commitments to redistribute entire tools.

## Milestones and acceptance gates

| Milestone | Deliverable | Completion gate |
| --- | --- | --- |
| 0 — foundation decision | Architecture records, source/license audit, complete parity ledger, design tokens, toolchains and three-target smoke builds; service/FFI/Wayland feasibility prototypes | Windows/Linux/Android each build; Rust event path works through each UI; background lifecycle and packaging risks have concrete results |
| 1 — useful local alpha | Real discovery, QR/verified pairing, trust/revocation, file/text/link transfer, permission-correct clipboard actions, basic device status and CI artifacts | Pair real Windows/Linux/Android peers; exercise PC-to-PC and phone paths; transfer a large file with verified hash; reconnect and deny permissions cleanly |
| 2 — daily-use features | Transfer resume/directories/queues, notifications/replies, media/volume, battery/connectivity, find/lock, input/presenter, commands and contacts/SMS paths | Feature-ledger tests pass for each supported direction; UI closed/background operation works; interruption/restart recovery verified |
| 3 — photos and networks | Gallery browsing, selective photo backup, device groups, Tailscale endpoints and chosen built-in remote transport | Large-library browsing stays responsive; backups resume without duplicate/conflicting originals; direct/relay switching and multi-network tests pass |
| 4 — advanced parity and control | Drawing/input-device sharing, screen-saver inhibition, virtual-display adapter, KDE compatibility adapter, remaining platform parity, session screen/control, two-way sync, browser/CLI automation | Remaining upstream items have implementations or documented OS restrictions; compatibility passes against pinned KDE peers; control grants/revocation work; sync conflicts/deletions tested |
| 5 — consumer release | Installers/upgrades, accessibility/localization review, performance reports, security review, release docs and signed distribution pipeline | Complete tested support matrix, no unresolved critical security/data-loss defects, verified install/update/uninstall and clear capability documentation |

Milestones are delivery gates, not claims that a scaffold or visual prototype completes the product. Build incremental working releases and push coherent tested commits after implementation is approved. Refine time estimates after milestone 0; promising a full production competitor before proving the platform integrations would be unreliable.

## Efficiency targets and validation

These are initial engineering budgets, not existing benchmark results. Record fixed reference hardware, network RTT, OS versions, datasets, sampling method and release build settings before assessing them.

| Metric | Initial target |
| --- | --- |
| Desktop background process, UI closed, paired but idle | Under 50 MiB RSS; under 0.5% of one CPU core averaged over the test window |
| Desktop open, ordinary device page | Under 250 MiB total process-tree RSS before large photo caches |
| Interface responsiveness | Smooth 60 Hz interactions; p95 frame work within 16.7 ms where applicable |
| App opening | Under 2 seconds to usable UI on reference hardware |
| First local pairing | At least 95% task completion in representative home-network tests; median under 60 seconds |
| Clipboard delivery | p95 under 150 ms on the defined low-latency LAN, after permitted OS access |
| Large-file throughput | At least 80% of a comparable direct encrypted-stream baseline on the same disks/network |
| Gallery | Useful first previews within 1 second of available metadata; responsive scrolling at 50,000 items |
| Android paired idle battery | Aim for no more than 2 percentage points extra consumption over an 8-hour controlled comparison |

Start with event-driven providers, bounded queues/caches, streaming I/O, retry backoff, adaptive heartbeat intervals and on-demand media encoding. Profile before optimizing. Test slow links, cellular/Wi-Fi changes, NAT/relay paths, sleep/resume, revoked grants, low storage, Unicode names, 10,000-file batches and process death.

Security tests cover malicious peers, forged/replayed pairing, oversized frames, traversal, identity changes, downgrade attempts, UI IPC misuse and revoked capabilities. Transfer/sync tests must verify data integrity and deletion/conflict behavior. Android emulators complement physical-device battery/lifecycle testing; a passing CI build alone does not establish OEM or Wayland compatibility.

## GitHub Actions and distribution

- PR checks: Rust format/clippy/tests, TypeScript checks/lint, Android lint/unit tests, protocol/schema checks, license/dependency audits and targeted integration tests.
- Windows native runner: Rust daemon/core, Tauri production build, installer and install/launch smoke tests.
- Linux native runner: Rust tests, desktop build, `.deb`, `.rpm` and AppImage; desktop tests plus a separate KDE/GNOME integration matrix. Evaluate Flatpak after permission/provider feasibility.
- Android runner: pinned JDK/SDK/NDK, Rust arm64/x86_64 libraries, Gradle APK/AAB, emulator instrumentation and native [16 KB page-size compatibility](https://developer.android.com/guide/practices/page-sizes).
- Cache pinned toolchains and locked dependencies; pin workflow actions to immutable commits, use minimal token permissions, keep secrets out of PR builds and cancel superseded builds.
- Each successful implementation milestone produces downloadable development artifacts. Tagged releases add checksums, changelog, SBOM and build attestations where the repository plan supports them. [GitHub artifact attestations](https://docs.github.com/en/actions/how-tos/secure-your-work/use-artifact-attestations/use-artifact-attestations).
- Public signed releases need user-controlled Android signing material and Windows signing credentials. Updater signing is separate from Windows publisher signing. CI must clearly label development artifacts when production credentials are unavailable.
- Test upgrades and migrations, maintain a rollback/recovery path, and verify signatures before applying desktop updates. Distribution on Google Play, Microsoft Store or Flathub requires the relevant publisher setup; GitHub releases are the first distribution path.

## KDE interoperability and licensing decision

Recommend a native OneConnect protocol with an isolated optional KDE Connect compatibility adapter. This allows migration/interoperability while keeping new transfer and remote features explicit. Current audited KDE desktop master uses protocol version 8, with mDNS/UDP discovery, TLS, pinned paired certificates and identity/downgrade checks. Compatibility must be tested against pinned upstream versions and negotiate capabilities accurately; it is a milestone 4 deliverable. [Pinned LAN implementation](https://github.com/KDE/kdeconnect-kde/blob/98afc3455afce3b1a79145975077f39ab78e4a63/core/backends/lan/lanlinkprovider.cpp), [packet version](https://github.com/KDE/kdeconnect-kde/blob/98afc3455afce3b1a79145975077f39ab78e4a63/core/networkpacket.cpp).

Keep a record of reviewed upstream files, licenses and any copied code/assets. Propose GPL-3.0 for an open-source successor, with exact original-code and reused-file notices decided by the audit. Inspected KDE files include `GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL`; other files have other licenses. Reviewing code does not mean it has been incorporated. Choose the project license before importing upstream code, and include required notices/source distribution when shipping reused components. [Pinned desktop README](https://github.com/KDE/kdeconnect-kde/blob/98afc3455afce3b1a79145975077f39ab78e4a63/README.md), [Android README](https://github.com/KDE/kdeconnect-android/blob/7bd17a756ec25b566f14372f1462752a20d051e5/README.md), [GPLv3 terms](https://www.gnu.org/licenses/gpl-3.0.html).

## Audited upstream feature inventory

This is the source baseline for the implementation ledger. All OneConnect entries remain planned. Source-tree presence does not establish platform availability.

Desktop snapshot: `98afc3455afce3b1a79145975077f39ab78e4a63`, 31 plugin roots. [Pinned plugin tree](https://github.com/KDE/kdeconnect-kde/tree/98afc3455afce3b1a79145975077f39ab78e4a63/plugins), [build conditions](https://github.com/KDE/kdeconnect-kde/blob/98afc3455afce3b1a79145975077f39ab78e4a63/plugins/CMakeLists.txt).

| Plugin | User outcome |
| --- | --- |
| `battery` | Battery status |
| `clipboard` | Clipboard sharing |
| `connectivity-report` | Phone network/signal status |
| `contacts` | Contacts |
| `digitizer` | Pressure-sensitive drawing tablet |
| `findmyphone` | Ring another device |
| `findthisdevice` | Respond to ringing |
| `lockdevice` | Lock/state |
| `mmtelephony` | ModemManager calls |
| `mousepad` | Receive pointer/keyboard |
| `mpriscontrol` | Receive media commands |
| `mprisremote` | Send media commands |
| `notifications` | Receive notifications |
| `pausemusic` | Pause during calls |
| `ping` | Ping |
| `presenter` | Presentation remote |
| `remotecommands` | Trigger command shortcuts |
| `remotecontrol` | Send pointer input |
| `remotekeyboard` | Send keyboard input |
| `remotesystemvolume` | Change peer volume |
| `runcommand` | Execute configured commands |
| `screensaver-inhibit` | Keep desktop awake |
| `sendnotifications` | Send notifications |
| `sftp` | File browsing |
| `share` | Files, URLs, text |
| `shareinputdevices` | Cross-edge input sharing |
| `shareinputdevicesremote` | Input-sharing counterpart |
| `sms` | SMS/MMS integration |
| `systemvolume` | Receive volume commands |
| `telephony` | Call events |
| `virtualmonitor` | Virtual display |

Upstream qualifications: Windows currently omits the battery plugin; input sharing and ModemManager integration are Linux-only in the desktop build; digitizer has a Linux backend; virtualmonitor invokes external KRDP/RDP components. OneConnect should improve platform coverage where feasible and record every remaining restriction. [Digitizer backend](https://github.com/KDE/kdeconnect-kde/blob/98afc3455afce3b1a79145975077f39ab78e4a63/plugins/digitizer/digitizerplugin.cpp), [virtual monitor](https://github.com/KDE/kdeconnect-kde/blob/98afc3455afce3b1a79145975077f39ab78e4a63/plugins/virtualmonitor/virtualmonitorplugin.cpp).

Android snapshot: `7bd17a756ec25b566f14372f1462752a20d051e5`, 24 plugin directories/loadable implementations. [Pinned tree](https://github.com/KDE/kdeconnect-android/tree/7bd17a756ec25b566f14372f1462752a20d051e5/src/main/java/org/kde/kdeconnect/plugins).

```text
battery                 clipboard               connectivityreport
contacts                digitizer               findmyphone
findremotedevice         inputdevicesreceiver    mousepad
mousereceiver           mpris                   mprisreceiver
notifications           ping                    presenter
receivenotifications    remotekeyboard          remotekeyboardime
runcommand              sftp                    share
sms                     systemvolume            telephony
```

The Android inventory includes receiving desktop notifications, shared-input receiving, accessibility-backed mouse input and an optional input method. Track these as distinct permission/direction rows rather than folding them into a generic remote-control checkbox. [Shared-input receiver](https://github.com/KDE/kdeconnect-android/blob/7bd17a756ec25b566f14372f1462752a20d051e5/src/main/java/org/kde/kdeconnect/plugins/inputdevicesreceiver/InputDevicesReceiver.kt), [keyboard IME](https://github.com/KDE/kdeconnect-android/blob/7bd17a756ec25b566f14372f1462752a20d051e5/src/main/java/org/kde/kdeconnect/plugins/remotekeyboardime/RemoteKeyboardIMEPlugin.kt).

## Current workspace and next action

Repository: `C:\Users\1thom\Documents\GitHub\oneconnect`, remote `tnewman-afk/oneconnect`, implementation branch `codex/foundation`. It began with only `README.md` and one initial commit. Option A now has a real Rust TLS engine, desktop native host/UI, Android Compose/JNI app, tests and three-target build workflows.

Bootstrap installed and verified Rust 1.99.0/MSVC and Android JDK 21/SDK 36/NDK 28.2. Node 24, Git and GitHub CLI are available. Linux builds and Android emulator integration run on native GitHub runners; no Mac is required for the target set. Local Windows Android emulation lacks a working hypervisor, so compilation does not substitute for the CI/physical-device tests.

Continue milestone 0/1 validation and push tested development commits. Code-comparison pairing and default-off native battery sharing are implemented, with three fresh Android emulator pairing/consent/file rounds passing CI. QR pairing, connectivity status and the full real-device matrix remain open alpha gates. Then continue through daily-use providers, photos/remote networks, advanced parity and consumer release gates. A committed workflow or polished preview alone does not mark a gate complete.
