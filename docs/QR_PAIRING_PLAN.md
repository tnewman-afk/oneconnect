# QR pairing implementation gate

Reviewed 13 October 2026. This is the next implementation design, not a shipped feature. Windows/Linux display an invitation; Android scans it. Manual numeric addresses and explicit incoming requests remain available. The shared engine now provides exact connection receipts, session-bound consent and enforced monotonic consent expiry as prerequisites.

## Enrollment

Use a bounded `oneconnect://pair/v1#` payload containing the issuer certificate fingerprint, a random invitation identifier, a 256-bit secret, up to four numeric reachable IPv4 endpoints and an advisory expiry. A strict Rust parser rejects unknown/duplicate fields, malformed or oversized encodings, DNS names, invalid ports and non-host endpoints. Do not put a claimed device name in the invitation; show the name from the authenticated Hello.

Keep only one invitation in memory, with a 120-second monotonic deadline. Store the secret's hash; return the display payload only to the explicit creation request, never through general snapshots, persistence or mDNS. A new code replaces the old invitation. Closing its view revokes that exact identifier. Stop/restart invalidates it.

The scanning client pins the certificate fingerprint before sending its Hello or invitation secret. Add a versioned Hello claim and atomically consume the valid invitation under the engine state lock, binding it to the actual client certificate and TLS-exporter session. Simultaneous claims, replay, replacement, expiry, wrong fingerprints and wrong secrets fail. A failed/rejected/disconnected claim remains consumed. Creating an invitation or possessing its secret never sets either approval flag: compare the existing TLS-bound code and approve on both devices.

A new Hello field requires a deliberate protocol/ALPN version update because current decoding rejects unknown fields. The existing pairing-consent deadline is now monotonic and checked by approval, pending receipt and trust completion APIs, including idle/partial-read expiration. Invitations must use their own monotonic deadline as well. No downgrade or network-isolation bypass is implied by scanning.

## Native interface

Desktop: create/revoke commands with narrow arguments, a crisp high-contrast QR, expiry, New code and nearby/manual alternatives. Use a native Rust encoder with only the required features. Render a bounded matrix with ordinary SVG elements or use an image URI; do not inject markup. Animate the surrounding pane, keeping QR modules still.

Android: request Camera only when Scan is chosen; camera hardware is optional. Handle denial, unavailable cameras and leaving the foreground. Use a bundled offline QR decoder with one analysis worker, bounded luminance frames, a modest cadence and latest-frame backpressure. Always close frame ownership and stop/unbind after result, cancellation or backgrounding. Evaluate and lock CameraX/ZXing versions against this repository's actual SDK/AGP requirements before adding dependencies. [Permission guidance](https://developer.android.com/training/permissions/requesting), [CameraX analysis](https://developer.android.com/media/camera/camerax/analyze), [optional camera features](https://developer.android.com/guide/topics/manifest/uses-feature-element).

## Required evidence

Test strict parsing, wrong identity/secret, expiry, cancellation/replacement, simultaneous claims, replay across sessions/devices/restart, late approval and protected actions before both approvals. Verify native QR encoding through Android decoding using generated images, then scan real Windows and Linux displays with a physical Android phone. UI checks must cover camera denial, lifecycle cleanup, exact receipt selection and manual recovery. Built-in NAT traversal/relay remains a separate transport milestone.
