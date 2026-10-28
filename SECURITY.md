# Security

OneConnect is an early development alpha. These are implemented controls and current boundaries, not a completed independent security audit.

## Connections and pairing

TLS 1.3 is mandatory, with mutual certificate-key verification, persistent certificate fingerprints and early data disabled. Unknown identities have a restricted comparison-code pairing session. Codes are bound to the current TLS session and both device fingerprints; approving on only one device does not authorize content. Both users must compare the full code before approval. Stale approvals, repeated identities, incompatible protocol versions, oversized frames and unpaired protected actions fail closed.

Discovery broadcasts a device name, platform, identifier and connection endpoint on the local network. Those labels are unauthenticated hints until verified through TLS. An existing Tailscale route supplies reachability; it does not replace OneConnect pairing. This build has no public control API, hosted relay or account service.

Trust is saved atomically before a session becomes authorized. Forgetting a device revokes protected actions and closes its session. Trusted automatic reconnect checks the expected certificate fingerprint before exchanging application identity. Device certificate/key corruption causes an error rather than silently generating a replacement identity.

Connection receipts identify the exact validated peer, session and pairing request before a user interface shows its code. Completion requires the same still-current session and request under the state lock; rejection and forgetting invalidate that authority before transport cleanup. A delayed completion cannot restore revoked trust or approve a replacement session. A full writer queue leaves local approval unset and retryable, while local rejection still closes the connection. Receipt timeout/cancellation cleans up only its owned session. Dialog dismissal invalidates UI callbacks; a synchronous native connection already underway can still finish as an unapproved request, subject to pairing expiry.

Unapproved sessions have a runtime-only 120-second monotonic consent deadline set after their authenticated Hello. Pending receipts, local approval and trust completion check this deadline; adjusting the wall clock cannot extend it. The reader's deadline also interrupts an idle or incomplete frame and checks again before dispatching a frame which races expiry. An already completed, still-current pairing retains its trust and sharing grants after the enrollment deadline.

## Local storage and IPC

QR enrollment uses one runtime-only invitation with a 120-second monotonic deadline and a random 256-bit secret whose hash is retained by the issuer. Strict bounded parsing accepts at most four canonical numeric IPv4 host endpoints, with no DNS or automatic URL execution. The client pins the issuer's certificate before sending its Hello or secret, then requires an acknowledgement matching the invitation identifier and TLS-exporter session before delivering its connection receipt. The issuer consumes a valid claim atomically; possession never approves either endpoint. New codes, exact-identifier cancellation and restart invalidate the invitation. Cancelling also invalidates its unfinished pairing under the consent lock; established trust and grants remain intact.

Only explicit creation returns the invitation payload over same-user IPC. The desktop webview receives its QR matrix, identifier and lifetime; that matrix still represents a secret and must not be captured in diagnostics. General snapshots contain only the matched invitation identifier, peer and session. Camera images are decoded offline on Android with bounded luminance buffers, one worker and latest-frame backpressure; leaving the scanner pauses/unbinds the camera. This revision uses protocol v5 and ALPN `oneconnect/5`; all endpoints must update together. Device names in discovery announcements are unauthenticated and never rename a paired device; only the paired device's own `profile` message over its authenticated session can.

Windows signing keys are protected using current-user DPAPI and private storage ACLs. Startup explicitly protects existing state files as well as the directory, using validated no-follow handles; foreign owners, reparse points and multiply linked state files fail closed. Android stores an AES-256-GCM wrapped key using Android Keystore, with certificate data authenticated as associated data and backup disabled. Decrypted signing bytes remain in process memory. Hardware-backed key storage depends on the device; it is not promised.

Linux signing keys are private files in a current-user directory (0700 directory, 0600 key), sealed with ChaCha20-Poly1305 under a random 32-byte key stored in the Secret Service (GNOME Keyring, KWallet) for that storage folder. An older unsealed key is sealed on next start. Without a Secret Service the key stays an unsealed private file; once sealed, a missing or locked keyring stops OneConnect from starting rather than replacing the identity. Key rotation/recovery is unfinished. Encryption in transit does not provide encryption of received files or protection from a compromised logged-in user.

Desktop IPC uses a private same-user Unix socket or a local named pipe with an explicit user DACL and remote clients rejected. Rust clients verify the server's user before sending a request. A file lock prevents multiple daemons using one identity. The UI exposes a typed command allowlist and local assets with CSP; arbitrary file paths come only from the native file picker.

## Content limits

- Text: 32 KiB per message; session inbox bounded by 200 items and 256 KiB of text. Contents are session memory, not a persistent clipboard archive.
- Files: 10 GiB per file; 64 KiB stream chunks, 32 queued frames, four incoming files per connection and 16 active transfers globally.
- Devices: 16 concurrent sessions and 256 discovered peer records; IPC has 16 concurrent clients.
- Connection and pairing timeouts limit stalled work. Pairing approvals expire with their session.
- Cross-platform names reject traversal, control characters and Windows reserved names. Received files are hash-checked before publication and never overwrite an existing destination.
- Diagnostics redact file names, comparison codes and shared message contents. Tests use generated content and temporary identities.

Pairing initially allows file and text receipt. Each paired device has independent incoming file and text controls; text includes links and explicit clipboard shares. Blocking files rejects new offers and cancels active incoming transfers before publication. Blocking text prevents new content entering Inbox. These local controls do not delete already received content or prevent outgoing sharing. Permission changes are saved atomically before taking effect; a failed save returns an error and leaves the previous choice in force.

Clipboard automation, outgoing library access and media control each require separate per-device grants, off by default. Sync messages require clipboard consent at both endpoints and respect incoming text blocking. Manual clipboard messages replace the OS clipboard. Remote library requests contain opaque UUIDs; only explicitly published app-owned copies are listed, in pages of 40 (maximum 200). Removing library access stops further reads during outgoing downloads; an already queued chunk may still be in flight. Media commands are bounded, checked against the current player’s advertised actions and rechecked against consent immediately before the OS call. Receive prompts, quotas and permission audit history remain later work. Received files are not automatically opened or executed.

Battery level and charging status are disclosed only to a paired peer with a saved outgoing battery grant. This grant starts off, including migration from older trust files, and resets after forgetting/re-pairing. Native updates are coalesced and bounded; blocked peers cannot request a reading or change the local grant. Revocation withdraws pending status, although one frame already committed to the writer can arrive afterward. Provider data expires after 90 seconds without a successful reading, independently of UI polling. Received readings are runtime-only, timestamped locally and cleared after 120 seconds without refresh or on disconnect. The desktop webview cannot inject a battery reading; only native platform providers supply it.

## Known unfinished work

Signed distribution/update validation, dependency vulnerability/SBOM gates, external cryptographic review, fuzzing, consent for additional capabilities, persistent resume, disk quotas, secure Linux key wrapping, certificate rotation and formal remote-relay review remain release gates. A crash may leave an unverified `.oneconnect-*.part` file in the receive directory; it is never presented as completed content. Windows receive filesystems must support same-directory hard links; Android/Linux require atomic no-replace rename support. Unsupported filesystems fail without overwriting existing content.

Notifications, SMS, screen capture, input control and remote command execution have not been enabled, so their planned permission models are not claimed as implemented. Android targets API 36; API 37 local-network permission support is a tracked migration.

## Reporting

Use the repository's private vulnerability reporting channel when available, or contact its maintainer privately. Avoid posting device keys, pairing codes, personal transferred content or local filesystem paths in a public issue. Include the commit, platform, reproducible steps and a generated-content proof when possible.
