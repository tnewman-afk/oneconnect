# QR pairing implementation and acceptance

Implemented 24 October 2026 in the development alpha. Windows/Linux display an invitation; Android scans it. Manual numeric addresses and explicit incoming requests remain available. Validation for the exact revision is recorded in [VALIDATION.md](VALIDATION.md); physical screen-to-camera acceptance remains open.

## Enrollment

Use a bounded `oneconnect://pair/v1#` payload containing the issuer certificate fingerprint, a random invitation identifier, a 256-bit secret, up to four numeric reachable IPv4 endpoints and an advisory expiry. A strict Rust parser rejects unknown/duplicate fields, malformed or oversized encodings, DNS names, invalid ports and non-host endpoints. Do not put a claimed device name in the invitation; show the name from the authenticated Hello.

Keep only one invitation in memory, with a 120-second monotonic deadline. Store the secret's hash; return the display payload only to the explicit creation request, never through general snapshots, persistence or mDNS. A new code replaces the old invitation. Closing its view revokes that exact identifier. Stop/restart invalidates it.

The scanning client pins the certificate fingerprint before sending its Hello or invitation secret. Add a versioned Hello claim and atomically consume the valid invitation under the engine state lock, binding it to the actual client certificate and TLS-exporter session. Simultaneous claims, replay, replacement, expiry, wrong fingerprints and wrong secrets fail. A failed/rejected/disconnected claim remains consumed. Creating an invitation or possessing its secret never sets either approval flag: compare the existing TLS-bound code and approve on both devices.

The claim and session-bound `InvitationAccepted` acknowledgement use protocol v3 and ALPN `oneconnect/3`. The client requires the exact invitation identifier and TLS-exporter session before delivering a receipt, including rejection of missing or mismatched acknowledgements. The pairing-consent and invitation deadlines are independently monotonic. No downgrade or network-isolation bypass is implied by scanning.

## Native interface

Desktop: create/revoke commands with narrow arguments, a crisp high-contrast QR, expiry, New code and nearby/manual alternatives. Use a native Rust encoder with only the required features. Render a bounded matrix with ordinary SVG elements or use an image URI; do not inject markup. Animate the surrounding pane, keeping QR modules still.

Android: CameraX 1.6.2 and ZXing core 3.5.4 are pinned and dependency-locked against SDK 36 / AGP 8.13.2. Camera permission is requested only by the scanner's explicit Allow camera action; camera hardware is optional and an address fallback remains available. A single analysis worker decodes QR only, with latest-frame backpressure, a 250 ms cadence and at most 921,600 luminance pixels. Padded/interleaved rows are copied with bounds checks. Every frame closes, and generation ownership prevents a decoded result from arriving after pause, resume or close. Camera use unbinds on result, cancellation and leaving the foreground. No image upload, image persistence or automatic link execution exists. [CameraX releases](https://developer.android.com/jetpack/androidx/releases/camera), [ZXing releases](https://github.com/zxing/zxing/releases), [permission guidance](https://developer.android.com/training/permissions/requesting).

## Required evidence

Test strict parsing, wrong identity/secret, expiry, cancellation/replacement, simultaneous claims, replay across sessions/devices/restart, late approval and protected actions before both approvals. Verify native QR encoding through Android decoding using generated images, then scan real Windows and Linux displays with a physical Android phone. UI checks must cover camera denial, lifecycle cleanup, exact receipt selection and manual recovery. Built-in NAT traversal/relay remains a separate transport milestone.
