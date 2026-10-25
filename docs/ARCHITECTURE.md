# Architecture implemented in the alpha

## Components

```mermaid
flowchart LR
  D[Desktop React UI] --> H[Tauri typed commands]
  H --> I[Same-user IPC]
  I --> B[Independent Rust daemon]
  A[Android Compose UI] --> K[Kotlin service and providers]
  K --> J[Small JNI boundary]
  J --> R[Shared Rust engine]
  B --> R
  R --> N[TLS 1.3 TCP peers]
  R --> M[mDNS discovery]
```

`crates/core` owns identity/trust, connections, pairing, transfer jobs and bounded session history. `crates/daemon` owns desktop IPC and a process lock. `crates/cli` provides redacted diagnostics and a loopback smoke check. `crates/android-ffi` owns JNI entry points and native lifetime handling. Android's service owns the engine; a stale service instance cannot stop a newer owner.

The first implementation uses bounded versioned JSON control messages and binary file chunks over TLS/TCP. Protobuf/QUIC, SQLite, UniFFI and built-in remote relays remain design candidates from the proposal, not dependencies that have already been integrated. Split the small core crate as independent feature providers become necessary.

## Identity and trust

Each device has a persistent Ed25519 key and self-signed certificate. The SHA-256 fingerprint of the complete certificate identifies the peer. TLS 1.3 verifies possession of the certificate key. Unknown certificates can establish a restricted pairing session; they cannot send protected content. Discovery names and claimed identities are hints until the TLS certificate and Hello identity agree.

A fresh TLS exporter plus both sorted fingerprints produces the comparison code. Both devices must explicitly approve that session. Trust is persisted atomically before authorization. Reconnecting devices must recognize each other's paired state; a forgotten device returns to verification. Background reconnect checks the expected fingerprint before disclosing the local Hello. The lower fingerprint initiates, avoiding simultaneous reconnect churn; attempts are bounded.

An outgoing connection now returns a typed receipt only after the peer's Hello is validated and its exact session and pairing request are installed. TCP, TLS and Hello share one 20-second monotonic deadline. The receipt identifies the certificate fingerprint, TLS session and optional pairing request; both interfaces select this exact request rather than the first request in a snapshot. Incoming requests require explicit selection. A missing selected request ends the flow unless the chosen peer is authoritatively paired; another device's request cannot replace it. Closing a dialog invalidates its pending UI callbacks but does not cancel synchronous IPC/JNI work already underway; an eventual unapproved request remains subject to the engine's pairing expiry.

Before receipt delivery, cancellation owns and aborts only that connection task. Session cleanup matches the exporter identifier before removing state, so old cleanup cannot remove a newer connection. Pairing completion, rejection and forgetting validate/invalidate the exact current session and pending request under the same state lock. A delayed approval cannot restore trust after revocation or clear a replacement's request. Approval reserves a bounded writer slot before recording local consent, leaving a full/closed queue retryable; rejection closes its session even when its best-effort rejection frame cannot enqueue. Concurrent completion of the same authorized session is idempotent and retains saved grants.

Each validated Hello starts a 120-second runtime-only monotonic pairing deadline. Pending receipt delivery and approval/trust commit enforce it. A dedicated reader timer expires an unapproved session even during an idle or partial frame read; a post-read check covers simultaneous frame/expiry readiness. Already authorized sessions remain valid. The deadline remains runtime-only and does not change persisted trust.

QR enrollment has a separate single-use, 120-second monotonic invitation. Native desktop code selects up to four operational IPv4 endpoints; explicit IPC creation returns the payload, while the webview receives only its bounded QR matrix, identifier and lifetime. The scanner races pinned TLS handshakes under one total connection deadline, then sends exactly one claim to the winner. No losing or wrong-certificate endpoint receives a Hello or secret. The issuer consumes the secret hash under the registration lock and returns an invitation/session-bound acknowledgement. The client delivers its exact receipt only after checking that acknowledgement. Cancellation or replacement invalidates an unfinished matched session under the consent lock; an authorized pairing keeps its trust and grants. Neither scanning nor acknowledgement approves a device. See [QR enrollment](QR_PAIRING_PLAN.md).

Paired records carry local incoming file and text permissions. The engine enforces them independently of either UI; peer-supplied discovery/Hello data cannot change them. A permission change persists before taking effect. File revocation cancels active incoming jobs and shares a lock with final file publication, preventing publication after revocation succeeds. Older alpha trust records retain their original file/text allowance during migration. Text permission also covers links and explicit clipboard shares.

## Protocol v3

TLS ALPN is `oneconnect/4`. A network frame is a four-byte big-endian payload length followed by a type byte. Type 1 carries a JSON control message; type 2 carries a 16-byte transfer UUID and binary data. Unknown fields/types/versions are rejected. Control and file data are bounded before allocation. All endpoints must update together; older alpha peers fail the version/ALPN check.

Hello identifies protocol version, certificate fingerprint, device label, platform, listener port, remembered paired state and an optional invitation claim. Restricted operations are Hello, the invitation acknowledgement, fresh pairing approval/rejection and keepalives. Paired operations are text/clipboard/link, battery status/withdrawal, file offer/accept/chunk/end/result, shared-library listing/download, media status/playback commands, cancellation and forgetting a peer. There is no shell-command execution or remote input operation in v4.

Battery disclosure has its own outgoing per-peer grant, default false for migrated and newly paired devices. The engine saves the grant before publishing, coalesces native updates outside the transfer frame queue, limits changed readings to one every two seconds and refreshes unchanged readings every 30 seconds. A withdrawal bypasses the rate limit. One frame already committed to the writer before revocation may arrive later; its next dispatch withdraws the reading. Local provider data expires after 90 seconds without a successful fresh reading, including while no UI polls the engine; an unchanged provider reading still renews freshness. Receivers assign their own timestamp and expire status after 120 seconds using monotonic time. Disconnect, unpair and restart clear readings; trust files contain only the consent choice. A new pairing resets consent.

Text is capped at 32 KiB. Files are capped at 10 GiB, streamed in 64 KiB chunks through a bounded queue. The sender hashes before offering, then streams the file. The receiver validates the name, length and final SHA-256 digest in a temporary file. Atomic publication never replaces an existing destination and retries with a collision suffix. Android/Linux use `renameat2(RENAME_NOREPLACE)`; Windows uses a same-directory hard link. Unsupported filesystems return an error without a replacing-rename fallback. Directories, persistent queues, block resume and automatic content synchronization are not implemented.

Android's [app SELinux policy](https://android.googlesource.com/platform/system/sepolicy/%2B/e6945d00463ba1c55b4cfd560757b28536f6fba1/private/app_neverallows.te) prohibits hard links, including in app storage. The [Android 10 syscall whitelist](https://android.googlesource.com/platform/bionic/+/android10-release/libc/SECCOMP_WHITELIST_COMMON.TXT) includes `renameat2`; direct syscall use avoids depending on the [Bionic symbol introduced in API 30](https://android.googlesource.com/platform/bionic/+/main/libc/include/stdio.h).

## Platform boundaries

The desktop webview uses local assets and a strict CSP. It can submit only typed allowlisted actions. A native picker supplies outgoing paths; web content cannot ask the daemon to read an arbitrary file. Desktop clipboard access happens on explicit sends or after per-device clipboard sync consent. The per-user daemon retains clipboard ownership for Linux and applies incoming clipboard messages independently of the webview. Android only reads for automatic sync while its activity has focus.

Desktop Settings requests a bounded native inventory of operational IPv4 interfaces only when shown or explicitly refreshed. The default desktop listener is IPv4; the inventory excludes loopback, link-local, multicast, unspecified and broadcast addresses, retaining point-to-point and private overlay hosts. It performs no DNS lookup, records no addresses on disk and makes no reachability claim. Copying an endpoint requires a user action. The native file picker starts in Downloads/Home and retains only the last accepted parent directory in process memory.

Android uses SAF/share intents without broad filesystem access. It stages selected provider streams into private cache through a bounded copy buffer, then passes a path to Rust. Completed/cancelled staging files are removed. Incoming files stay private until an explicit share/save action. Keystore wraps the signing key; plaintext signing bytes exist in memory for Rust TLS and are never persisted by the Android engine path.

Both apps accept up to 32 selected files in a process-owned queue. Desktop picker paths stay in native Rust state; the webview receives only names, progress and opaque batch identifiers. Android prepares one provider stream at a time and records source/job ownership before a dispatch result can be lost to coroutine cancellation. Both wait for the current native job's terminal state before advancing and recheck peer readiness/capacity. Individual cancellation skips a file; batch cancellation stops its active job and remaining selections. Local unreadable sources are reported and skipped; native failure or uncertain receipts stop the remainder. Queues do not survive process exit, and an already dispatched desktop job can continue in the independent daemon.

Android releases native-owned staging and marks connections stopped only after an explicit successful JNI stop reply. An unconfirmed stop retains ownership/state and reports an error; its foreground service stays active if its own stop fails.

The desktop daemon remains independent when the UI closes. Android runs a user-visible connected-device foreground service and can be stopped by the OS or its Disconnect action. Its native read/decode, visible-state commit and staging cleanup share one gate with start/stop and dispatch ownership, preventing an older poll or delayed start from overwriting newer state. Both use two Rust runtime worker threads. Desktop snapshot polling removes its timer while the page is hidden and refreshes on return. Native batch polling runs only during selection or an active queue, also pausing while hidden; the Rust queue itself continues. Event subscription is a later optimization.

Windows requests WebView2's LOW memory target when its window loses focus and NORMAL when it regains focus. The COM call stays on the webview thread; unavailable interfaces or failed hints leave the app working. This is a [best-effort residency hint](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2_19?view=webview2-1.0.3537.50), not a fixed memory budget. It does not suspend scripts or native connections. Other platforms do not compile this Windows-specific module.

## Next interfaces

Extend the incoming file/text controls with capability negotiation and separate grants before notifications, media, photo libraries or input. Add stable transfer manifests and block verification before resume/sync. A remote transport must reuse existing app identities and grants, enforce invitation/relay authorization, and preserve revocation. KDE interoperability belongs in an isolated adapter against the pinned upstream protocol, with explicit license and downgrade testing.
