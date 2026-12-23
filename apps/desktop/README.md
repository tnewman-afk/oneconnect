# OneConnect desktop

Tauri 2 hosts a local React/TypeScript interface. An independent Rust background service performs discovery, authenticated pairing, file streaming and text sharing. Closing the window leaves that service running.

## Run

From this directory, run `npm ci`, then `npm run native:dev`. Use the repository's pinned Rust 1.99.0 toolchain, Node 24 and the platform's Tauri prerequisites. The native command builds and packages the daemon automatically. `npm run dev` runs the browser interface for design work; it deliberately shows an unavailable native service and cannot pair devices or access the clipboard.

Run `npm test` and `npm run build` for frontend checks. `npm run native:build` creates installers for the current platform. Windows uses WebView2 and MSVC; Linux requires WebKitGTK 4.1, GTK 3 and the documented Tauri build dependencies. Apple is outside the supported build matrix.

## Current behaviour

- Native discovery and a direct address fallback, including existing Tailscale endpoints. Settings lists this computer's operational IPv4 addresses with the current connection port and explicit Copy/Refresh controls. Listed interfaces do not establish reachability.
- A QR scan requires approval by name on the device showing the code. Other pairing methods require comparing the code and approving on both devices. Outgoing connections select only their validated receipt's request; incoming requests are selected explicitly. Connecting, waiting and ended states stay attached to the chosen device.
- Native selection of up to 32 files, a sequential queue, per-file results and cancellation. The picker starts in Downloads (Home if unavailable), then remembers the most recent accepted selection's folder for this app session. Selected paths and this temporary folder preference stay in Rust; the webview receives metadata and opaque batch IDs.
- Explicit text/URL sends, explicit clipboard read/send, and explicit copy of received content.
- Real connection, transfer and inbox state. Browser previews never invent online devices.
- Native battery readings from Windows and Linux, plus fresh remote battery gauges. **Battery level** in device details is an outgoing grant, off by default for each peer; it can be configured while that peer is offline.
- Light/dark themes, keyboard shortcuts, native modal focus management, reduced motion and contrast preferences.
- Phase 3 includes Ring, Lock, Keep awake, Open links, phone notifications/photos, media/volume, phone-to-PC input and quick actions, shared folders and opt-in clipboard sync. Each feature retains its own grant and platform restrictions; see the feature ledger and validation record for coverage. Accounts, hosted relays and advanced remote-control features remain in development.

The webview has no arbitrary shell or filesystem command. Daemon actions are typed and allowlisted. Only the native picker supplies a file path. Same-user named-pipe/Unix-socket IPC is handled by `oneconnect-daemon`. Packaged assets are local and the CSP denies remote content.

The main window owns one cancellable state stream. Closing or reloading it releases that stream even when the engine is quiet; the tray keeps its separate subscription. See `docs/DEVELOPMENT.md` at the repository root for refreshing stale development executables and daemon resources after changing native commands.

Files can be selected, dropped or sent from the tray/file manager to a paired offline device. The queue waits for it to reconnect and for a transfer slot, then sends one file at a time. Unsent files expire seven days after selection. Keep OneConnect running; closing its window leaves the queue in the tray, but pending selections disappear when the desktop process exits. An already dispatched transfer runs in the independent daemon. Unreadable sources are reported and skipped. Losing pairing, stopping the service or a native transfer failure stops remaining files; an uncertain dispatch reply is reported without retrying automatically. Cancel one transfer to skip it, or Cancel batch to stop its active transfer and remaining selections. Compatible peers also accept folders. The engine tracks dispatched sends for recovery, which requires the original source to remain available.

The background daemon reads system battery data every 30 seconds. Windows uses [GetSystemPowerStatus](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-getsystempowerstatus); Linux uses the kernel's [power-supply ABI](https://github.com/torvalds/linux/blob/master/Documentation/ABI/testing/sysfs-class-power), excludes peripheral batteries, and combines system packs only when comparable energy capacities are available. Missing or invalid hardware data stays unknown. Closing the window keeps an enabled grant active in the daemon; turn it off in device details to stop sharing. Both endpoints require the v5 alpha protocol.

Installers include the repository's GPL 3 license. The embedded assets include the Manrope font's OFL license and Lucide's ISC license under `public/licenses`. Production builds load their connection service from the installed application resources; only debug builds can fall back to a development checkout.

Windows upgrades and uninstallations use Restart Manager to stop the UI and background service at their exact installed paths before changing files. Development daemons and other installation directories are outside that check.

The connection service stores data in Tauri's per-user application config directory (`org.oneconnect.app`). Files arrive in the user's `Downloads/OneConnect` directory. UI theme preferences contain no shared content. Activity keeps messages for seven days by default. Clipboard items are excluded from saved Activity.
