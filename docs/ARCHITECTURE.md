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

## Protocol v1

TLS ALPN is `oneconnect/1`. A network frame is a four-byte big-endian payload length followed by a type byte. Type 1 carries a JSON control message; type 2 carries a 16-byte transfer UUID and binary data. Unknown fields/types/versions are rejected. Control and file data are bounded before allocation.

Hello identifies protocol version, certificate fingerprint, device label, platform, listener port and remembered paired state. Restricted operations are Hello, fresh pairing approval/rejection and keepalives. Paired operations are text/clipboard/link, file offer/accept/chunk/end/result, cancellation and forgetting a peer. There is no shell-command execution or remote input operation in v1.

Text is capped at 32 KiB. Files are capped at 10 GiB, streamed in 64 KiB chunks through a bounded queue. The sender hashes before offering, then streams the file. The receiver validates the name, length and final SHA-256 digest in a temporary file. A no-clobber hard link publishes a verified file with a collision suffix. Directories, persistent queues, block resume and automatic content synchronization are not implemented.

## Platform boundaries

The desktop webview uses local assets and a strict CSP. It can submit only typed allowlisted actions. A native picker supplies outgoing paths; web content cannot ask the daemon to read an arbitrary file. Clipboard creation/reads happen only on an explicit action. The clipboard owner stays alive while the UI is open on Linux.

Android uses SAF/share intents without broad filesystem access. It stages selected provider streams into private cache through a bounded copy buffer, then passes a path to Rust. Completed/cancelled staging files are removed. Incoming files stay private until an explicit share/save action. Keystore wraps the signing key; plaintext signing bytes exist in memory for Rust TLS and are never persisted by the Android engine path.

The desktop daemon remains independent when the UI closes. Android runs a user-visible connected-device foreground service and can be stopped by the OS or its Disconnect action. Both use two Rust runtime worker threads. Desktop snapshot polling pauses while the page is hidden; event subscription is a later optimization.

## Next interfaces

Add per-feature grants/capability negotiation before notifications, media, photo libraries or input. Add stable transfer manifests and block verification before resume/sync. A remote transport must reuse existing app identities and grants, enforce invitation/relay authorization, and preserve revocation. KDE interoperability belongs in an isolated adapter against the pinned upstream protocol, with explicit license and downgrade testing.
