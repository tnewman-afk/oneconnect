# Competitive review

Reviewed 11 October 2026. This is a source-backed capability review, not a measured ranking. OneConnect is an alpha and is not yet the strongest tool in this category. Benchmarks must use the same devices, files, network and task instructions.

| Reference | Where it sets a stronger standard today | OneConnect response |
| --- | --- | --- |
| [KDE Connect](https://kdeconnect.kde.org/) / [GSConnect](https://github.com/GSConnect/gnome-shell-extension-gsconnect) | Broad system integration and years of platform work | Keep the full plugin ledger; add real providers with permission/direction tests rather than decorative controls. |
| [LocalSend](https://github.com/localsend/localsend) | Simple account-free sharing, broad distribution and directory sending | Clear first connection, address fallback and helpful discovery failures are implemented. Multi-file/directory sending and distribution polish remain gaps. |
| [Syncthing](https://docs.syncthing.net/users/syncing.html) | Block verification/reuse, restart recovery and explicit conflict handling | Alpha verifies whole files and avoids destination replacement. Build durable block manifests/resume and conflict policies before offering sync or backups. |
| [scrcpy](https://github.com/Genymobile/scrcpy) | Mature Android screen/input pipeline and responsiveness | Measure interactive latency against it when implementing screen sessions; preserve Android consent and visibly active control. |
| [Phone Link](https://support.microsoft.com/en-us/windows/apps/phonelink/phone-link-requirements-and-setup) | Familiar Windows phone workflows and system integration | Add useful status, photo/notification integration and capability-specific setup while retaining Linux and PC-to-PC coverage. |
| [RustDesk](https://rustdesk.com/docs/en/client/android/) / [AirDroid](https://www.airdroid.com/personal/) | Established remote access and connection setup | Prototype direct/relay transport using app identity/grants, clear session controls and optional self-hosting. |
| [Join](https://joaoapps.com/join/) | Browser/device routing and automation | Extend the real CLI and later browser integration with explicit destinations and grants. |

The first source review changed implementation priorities: address fallback ships alongside discovery; transfers publish only verified data without replacement; paired peers reconnect with an expected fingerprint; diagnostics redact shared content; Android uses a native lifecycle and permission boundary. These are engineering choices inspired by the review, not comparative superiority claims.

## Repeatable comparison tasks

| Task | Record | Required improvement gate |
| --- | --- | --- |
| Pair two new devices on home Wi-Fi | Completion rate, time, prompts, failure recovery | A user can identify both devices, verify the code and recover from discovery failure. |
| Send a photo, 100 files and a 5 GiB file | Clicks, elapsed time, throughput, memory, battery | Hashes match; UI stays responsive; no unbounded allocation. Directory/batch task remains unsupported until implemented. |
| Interrupt Wi-Fi and restart one app | Lost progress, duplicates, reconnect time | No corrupted published file; resumed work must verify retained blocks when resume exists. |
| Receive a duplicate filename | Preservation, naming clarity, user decision | Existing content stays intact. |
| Browse 50,000 photos | First previews, memory, scroll timing | Preview cache bounded; original access separately approved. Currently unsupported. |
| Connect across two networks | Setup steps, direct/relay ratio, trust, revoke behavior | Transport changes preserve app identity and grants. Existing Tailscale addresses only in the alpha. |
| Leave a paired phone idle for eight hours | Baseline-adjusted battery and reconnect reliability | Publish hardware, OS, permissions and network conditions with results. |

Refresh primary sources at each milestone. Install/reference-test tools on dedicated test devices when practical. Record version numbers and failures as well as successes; do not infer speed or battery rankings from architecture or screenshots.
