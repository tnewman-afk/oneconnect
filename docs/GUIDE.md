# Using OneConnect

For an overview, start with the [README](../README.md).

## First connection

1. Open OneConnect on both devices on a reachable network.
2. On your computer, choose **Add device**. On Android, choose **Add device → Scan code**. Scan the code and confirm the named device on the computer. Only approve a scan you initiated.
3. For nearby devices, manual addresses or Bluetooth, compare the full verification code and approve on both devices. Use **Other ways** for a numeric IP address and connection port.
4. Choose a paired device and send files, text or your current clipboard. Select up to 32 files and follow the queue in Transfers. Ordinary text stays in Inbox; clipboard messages replace the receiving clipboard. Enable Synced clipboard on both devices to share future copies (Android sends while open, or from any app with [Shizuku](SHIZUKU.md)).
5. In device details, choose whether that device may send you files and photos or text and links. These choices also apply to clipboard shares and remain after restart.
6. To show your battery on another device, enable **Battery level** on desktop or **Share my battery** on Android. Battery sharing starts off for each paired device.

An existing Tailscale network can provide reachability through a manual address. OneConnect still verifies its own device identities. No account or hosted service is required for local connections.

File queues prepare one selection at a time. Keep OneConnect running for items still waiting in the picker queue. Paired transfers already handed to the engine can retry after disconnection. On Android, staged sends can also recover after the app process is killed. Stopping connections deliberately releases the staged copies. Cancelling a send leaves the original file untouched.

Pairing codes work once and expire after two minutes. Closing the code view cancels its unfinished pairing. QR scanning uses the camera only while the scanner is open; camera images stay on the phone. Physical screen-to-camera validation remains open.

Battery gauges use native readings and show charging or low-battery states. Offline, missing or expired readings stay hidden. This development revision uses protocol v5; update both devices together because earlier alpha builds cannot connect to it. [Validation](VALIDATION.md) identifies the exact revisions tested and the remaining physical-device checks.
