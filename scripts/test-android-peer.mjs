// SPDX-License-Identifier: GPL-3.0-only
// Uses only disposable test identities and generated content. Never target a personal app install.
import assert from 'node:assert/strict';
import { spawn, execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { createHash } from 'node:crypto';
import { mkdir, mkdtemp, readFile, writeFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { fixtureRpc } from './lib/fixture-ipc.mjs';

const exec = promisify(execFile);
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const args = process.argv.slice(2);
const option = (name, fallback) => args.includes(name) ? args[args.indexOf(name) + 1] : fallback;
const adb = option('--adb', 'adb');
const serial = option('--serial', process.env.ANDROID_SERIAL);
assert(serial && !serial.startsWith('--') && !/\s/.test(serial), 'Pass --serial for a dedicated emulator or disposable test device.');
assert(args.includes('--disposable-device'), 'This test clears app.oneconnect.android data. Pass --disposable-device only for a test device.');
const adbArgs = ['-s', serial];
// Let the OS assign the emulator fixture a free loopback port. The person's
// regular daemon may already own 45454 on all interfaces.
const explicitEndpoint = option('--invitation-endpoint');
const automatic = serial.startsWith('emulator-') && !args.includes('--invitation-endpoint');
assert(automatic || /^\d{1,3}(\.\d{1,3}){3}:45454$/.test(explicitEndpoint), 'A physical test device needs --invitation-endpoint with this disposable desktop peer’s reachable IPv4 address and port 45454.');
const fixtureBindAddress = automatic || (serial.startsWith('emulator-') && explicitEndpoint === '10.0.2.2:45454')
  ? '127.0.0.1' : explicitEndpoint.slice(0, -':45454'.length);
const runAdb = (...parameters) => exec(adb, [...adbArgs, ...parameters], { timeout: 30_000, maxBuffer: 8 * 1024 * 1024, windowsHide: true });
const apk = option('--apk', path.join(root, 'apps/android/app/build/outputs/apk/debug/app-debug.apk'));
const testApk = option('--test-apk', path.join(root, 'apps/android/app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk'));
const daemonExe = option('--daemon', path.join(root, 'target/release', `oneconnect-daemon${process.platform === 'win32' ? '.exe' : ''}`));
const reportId = option('--report-id');
// Phase 4 checks on the real Android engine: a folder keeps its structure, and
// a file cut off mid-transfer finishes from what the phone kept.
const foldersAndResume = args.includes('--folders-and-resume');
assert(reportId === undefined || /^[a-z0-9-]{1,32}$/.test(reportId), 'Report IDs must contain 1–32 lowercase letters, digits or hyphens.');
const reportRoot = path.join(root, '.artifacts', 'android-integration');
const artifacts = reportId ? path.join(reportRoot, reportId) : reportRoot;
const fixture = path.join(artifacts, `fixture-${Date.now()}`);
// Unix socket addresses are capped near 108 bytes; hosted workspace paths are
// already long. Keep only this disposable IPC state in a short private temp dir.
const temporaryRoot = path.resolve(tmpdir());
const storage = process.platform === 'win32'
  ? path.join(fixture, 'desktop-state')
  : await mkdtemp(path.join(temporaryRoot, 'oc-peer-'));
const inbox = path.join(fixture, 'desktop-inbox');
const sha256 = bytes => createHash('sha256').update(bytes).digest('hex');
const delay = ms => new Promise(resolve => setTimeout(resolve, ms));
await mkdir(storage, { recursive: true, mode: 0o700 });
await mkdir(inbox, { recursive: true, mode: 0o700 });
await Promise.all(['result.json', 'failure.txt'].map(name => rm(path.join(artifacts, name), { force: true })));

// The daemon is spawned here with a fresh private identity. This fixture IPC client
// must never be used as an application IPC client (the Rust client verifies peer credentials).
const endpoint = process.platform === 'win32'
  ? `\\\\.\\pipe\\oneconnect-${sha256(storage.toLowerCase()).slice(0, 24)}`
  : path.join(storage, 'control.sock');
const rpc = request => fixtureRpc(endpoint, request);
/** sha256 by path for files under the app's private data whose path contains `part`. */
async function androidHashes(part) {
  const { stdout } = await runAdb('shell', `run-as app.oneconnect.android sh -c "find . -type f -path '*${part}*' -exec sha256sum {} +"`);
  return Object.fromEntries(stdout.trim().split(/\r?\n/).filter(Boolean).map(line => {
    const [hash, ...rest] = line.trim().split(/\s+/);
    return [rest.join(' ').replace(/^\.\//, ''), hash];
  }));
}
async function foldersAndResumeChecks(peer) {
  console.log('Phase 4: sending a folder, then interrupting and resuming a 64 MiB file.');
  const folder = path.join(fixture, 'Holiday');
  const contents = { 'beach.bin': Buffer.alloc(300_000, 7), 'day 2/map.bin': Buffer.alloc(70_000, 3), 'day 2/deep/note.txt': Buffer.from('sunny') };
  for (const [name, bytes] of Object.entries(contents)) {
    await mkdir(path.dirname(path.join(folder, name)), { recursive: true });
    await writeFile(path.join(folder, name), bytes);
  }
  const sent = await rpc({ action: 'send_folder', peerId: peer.id, path: folder });
  assert.equal(sent.ok, true, sent.error);
  await waitFor('folder delivered to Android', async () => {
    const row = (await rpc({ action: 'snapshot' })).snapshot.transfers.find(job => job.id === sent.result);
    if (row?.status === 'failed' || row?.status === 'cancelled') throw new Error(`Folder ${row.status}: ${row.error}`);
    return row?.status === 'complete' && row;
  }, 60_000);
  const received = await androidHashes('/Holiday/');
  for (const [name, bytes] of Object.entries(contents)) {
    const match = Object.entries(received).find(([file]) => file.endsWith(`/Holiday/${name}`));
    assert(match, `Android kept ${name} inside Holiday/: ${JSON.stringify(Object.keys(received))}`);
    assert.equal(match[1], sha256(bytes), `${name} arrived intact`);
  }
  assert.equal(Object.keys(received).length, Object.keys(contents).length, 'Only the folder’s files arrived');

  // A new connection replaces a live one only when the device with the lower
  // identity dialed it, so the desktop's dial interrupts the phone's session
  // only when the desktop's identity sorts first. Fresh identities make that
  // about half of all rounds; the caller runs the round again otherwise.
  const local = (await rpc({ action: 'snapshot' })).snapshot.localDevice.id;
  if (!(local < peer.id)) {
    const error = new Error('Identity order keeps the phone’s connection; run this round again.');
    error.retry = true;
    throw error;
  }
  const androidPort = Number(peer.address?.split(':').pop());
  assert(androidPort > 0, `The phone’s listening address is known: ${peer.address}`);
  const large = Buffer.alloc(64 * 1024 * 1024);
  for (let i = 0; i < large.length; i++) large[i] = (i * 7) % 253;
  const source = path.join(fixture, 'resume.bin');
  await writeFile(source, large);
  const started = await rpc({ action: 'send_file', peerId: peer.id, path: source });
  assert.equal(started.ok, true, started.error);
  const row = async () => (await rpc({ action: 'snapshot' })).snapshot.transfers.find(job => job.id === started.result);
  const before = await waitFor('large file under way', async () => {
    const job = await row();
    return job?.transferredBytes >= 16 * 1024 * 1024 && job.transferredBytes;
  }, 60_000);
  // A second route to the phone: the desktop's new connection replaces the
  // phone's, as after a network change, cutting the transfer mid-file.
  forwardPort = (await runAdb('forward', 'tcp:0', `tcp:${androidPort}`)).stdout.trim();
  assert(/^\d+$/.test(forwardPort));
  const reconnected = await rpc({ action: 'connect', address: `127.0.0.1:${forwardPort}` });
  assert.equal(reconnected.ok, true, reconnected.error);
  // Watch closely: a resume waits, re-checks the file, then continues from
  // what the phone kept; a restart would fall back towards zero.
  let sawWaiting = false;
  let lowest = Infinity;
  const deadline = Date.now() + 180_000;
  let job;
  while (Date.now() < deadline) {
    job = await row();
    if (job?.status === 'queued' || job?.status === 'waiting') sawWaiting = true;
    if (job?.status === 'sending') lowest = Math.min(lowest, job.transferredBytes);
    if (['complete', 'failed', 'cancelled'].includes(job?.status)) break;
    await delay(20);
  }
  assert.equal(job?.status, 'complete', `Resumed file finished: ${job?.status} ${job?.error ?? ''}`);
  assert(sawWaiting, 'The sender waited for the phone instead of failing or carrying on');
  assert(Number.isFinite(lowest) && before < large.length, 'The test must observe progress on either side of the interruption');
  assert(lowest >= before / 2, `The send continued from what arrived (${lowest} after ${before}), not from the start`);
  const final = await androidHashes('resume');
  const file = Object.entries(final).find(([name]) => /(^|\/)resume( \(\d+\))?\.bin$/.test(name));
  assert(file, `Android published resume.bin: ${JSON.stringify(Object.keys(final))}`);
  assert.equal(file[1], sha256(large), 'The resumed file is identical');
  assert(!Object.keys(final).some(name => name.includes('.oneconnect-resume-')), 'No partial is left after publishing');
  return { folderFiles: Object.keys(contents).length, folderVerified: true, resumeBytes: large.length,
    resumeBytesBeforeCut: before, resumeLowestAfterCut: lowest, resumeVerified: true };
}
async function writeFixtureMarker(name, contents) {
  assert(['test-approved-code', 'test-controller-complete', 'test-battery-grant', 'test-pairing-invitation'].includes(name));
  const writer = spawn(adb, [...adbArgs, 'shell', `run-as app.oneconnect.android sh -c 'mkdir -p files && cat > files/${name}'`], { windowsHide: true, signal: AbortSignal.timeout(10_000) });
  const written = new Promise((resolve, reject) => {
    writer.on('error', reject);
    writer.on('close', code => code === 0 ? resolve() : reject(new Error(`Could not write fixture ${name}`)));
  });
  writer.stdin.on('error', () => {}); // The close/error event supplies the operation's failure.
  writer.stdin.end(contents);
  await written;
}
async function waitFor(description, fn, timeout = 120_000) {
  const deadline = Date.now() + timeout;
  let lastError;
  while (Date.now() < deadline) {
    if (instrumentFinished && (instrumentExitCode !== 0 || !/OK \(1 test\)/.test(instrumentOutput))) {
      throw new Error('Android native integration test failed; see the generated-fixture instrumentation report.');
    }
    try { const value = await fn(); if (value) return value; } catch (error) { lastError = error; }
    await delay(250);
  }
  throw new Error(`Timed out: ${description}${lastError ? ` (${lastError.message})` : ''}`);
}

let daemon;
let forwardPort;
let reversed = false;
let instrument;
let instrumentOutput = '';
let instrumentDone;
let instrumentFinished = false;
let instrumentExitCode;
let instrumentSignal;
let daemonLog = '';
try {
  daemon = spawn(daemonExe, ['--storage-dir', storage, '--receive-dir', inbox, '--name', 'Desktop integration fixture', '--bind-address', fixtureBindAddress, '--port', automatic ? '0' : '45454'], { windowsHide: true });
  daemon.on('error', error => { daemonLog += error.message; });
  daemon.stderr.on('data', bytes => { daemonLog += bytes; });
  const initial = await waitFor('desktop fixture start', () => rpc({ action: 'snapshot' }), 30_000);
  const port = initial.snapshot.localDevice.port;
  assert(Number.isInteger(port) && port > 0 && port <= 65535);
  const invitationEndpoint = automatic ? `10.0.2.2:${port}` : explicitEndpoint;
  console.log('Desktop fixture ready. Installing the debug app and test APK on the disposable device.');
  // A busy CI emulator can take well over 30 seconds to install the debug APK.
  for (const file of [apk, testApk]) {
    await exec(adb, [...adbArgs, 'install', '-r', file], { timeout: 180_000, maxBuffer: 8 * 1024 * 1024, windowsHide: true });
  }
  const cleared = await runAdb('shell', 'pm', 'clear', 'app.oneconnect.android');
  assert.equal(cleared.stdout.trim(), 'Success', 'The disposable app data must be cleared before starting a fresh native pairing fixture.');
  // Android Emulator's host alias reaches this disposable daemon. Keep the
  // invitation out of process arguments, diagnostics and durable reports.
  const invitation = (await rpc({ action: 'create_invitation', endpoints: [invitationEndpoint] })).invitation;
  assert(invitation && invitation.payload && Array.isArray(invitation.modules));
  await writeFixtureMarker('test-pairing-invitation', JSON.stringify({ payload: invitation.payload, modules: invitation.modules }));
  await runAdb('reverse', '--no-rebind', 'tcp:45454', `tcp:${port}`);
  reversed = true;
  await runAdb('logcat', '-c');
  instrument = spawn(adb, [...adbArgs, 'shell', 'am', 'instrument', '-w', '-r', '-e', 'class', 'app.oneconnect.android.NativeIntegrationTest#localPeerRoundTrip', '-e', 'peerAddress', '127.0.0.1:45454', '-e', 'bidirectional', 'true', 'app.oneconnect.android.test/androidx.test.runner.AndroidJUnitRunner'], { windowsHide: true });
  instrument.stdout.on('data', bytes => { instrumentOutput += bytes; });
  instrument.stderr.on('data', bytes => { instrumentOutput += bytes; });
  instrumentDone = new Promise(resolve => {
    instrument.on('error', error => { instrumentOutput += `\nInstrumentation launch failed: ${error.message}\n`; instrumentFinished = true; instrumentExitCode = -1; resolve(-1); });
    instrument.on('close', (code, signal) => { instrumentFinished = true; instrumentExitCode = code; instrumentSignal = signal; resolve(code); });
  });
  // Approval is possible only after the two independent endpoints report the same fresh code.
  const approval = await waitFor('matching Android and desktop verification codes', async () => {
    const snapshot = (await rpc({ action: 'snapshot' })).snapshot;
    const logs = (await runAdb('logcat', '-d', '-s', 'ONECONNECT_TEST:I', '*:S')).stdout;
    const match = logs.match(/ONECONNECT_PAIRING (\{[^\r\n]+\})/);
    if (!match || !snapshot.pairingRequests.length) return;
    const androidRequest = JSON.parse(match[1]);
    assert.equal(snapshot.pairingRequests.length, 1, 'A fresh disposable fixture must have only its expected pairing request.');
    const desktopRequest = snapshot.pairingRequests[0];
    assert.equal(snapshot.invitationMatch?.invitationId, invitation.id);
    assert.equal(snapshot.invitationMatch?.sessionId, desktopRequest.id);
    assert.equal(snapshot.invitationMatch?.peerId, desktopRequest.peerId);
    assert.equal(snapshot.invitationMatch?.active, true);
    assert.equal(desktopRequest.approvedLocally, false, 'Scanning cannot approve the issuing endpoint.');
    assert.equal(androidRequest.peerId, snapshot.localDevice.id);
    assert.equal(androidRequest.code, desktopRequest.verificationCode, 'Pairing codes must match before approval');
    assert.match(androidRequest.code, /^\d{5} \d{5}$/);
    return { androidRequest, desktopRequest };
  });
  await writeFixtureMarker('test-approved-code', approval.androidRequest.code);
  await rpc({ action: 'approve_pairing', requestId: approval.desktopRequest.id });
  const peer = await waitFor('mutually paired Android peer', async () => (await rpc({ action: 'snapshot' })).snapshot.peers.find(peer => peer.paired && peer.online));
  await waitFor('Android receiver ready', async () => (await runAdb('logcat', '-d', '-s', 'ONECONNECT_TEST:I', '*:S')).stdout.includes('ONECONNECT_READY'));
  // No grant has been written to the disposable phone. Confirm default-off
  // before asking its gated repository to opt in to actual OS battery data.
  for (let check = 0; check < 8; check++) {
    const snapshot = (await rpc({ action: 'snapshot' })).snapshot;
    assert.equal(snapshot.peers.find(device => device.id === peer.id)?.battery ?? null, null);
    await delay(250);
  }
  await writeFixtureMarker('test-battery-grant', 'allow');
  const expectedBattery = await waitFor('actual Android battery provider reading', async () => {
    const logs = (await runAdb('logcat', '-d', '-s', 'ONECONNECT_TEST:I', '*:S')).stdout;
    const match = logs.match(/ONECONNECT_BATTERY_SHARED (\{[^\r\n]+\})/);
    return match ? JSON.parse(match[1]) : undefined;
  }, 30_000);
  assert(Number.isInteger(expectedBattery.level) && expectedBattery.level >= 0 && expectedBattery.level <= 100);
  assert.equal(typeof expectedBattery.charging, 'boolean');
  await waitFor('opted-in Android battery over the encrypted session', async () => {
    const battery = (await rpc({ action: 'snapshot' })).snapshot.peers.find(device => device.id === peer.id)?.battery;
    return battery?.level === expectedBattery.level && battery?.charging === expectedBattery.charging;
  }, 30_000);
  await writeFixtureMarker('test-battery-grant', 'block');
  await waitFor('Android battery withdrawal after blocking', async () =>
    (await rpc({ action: 'snapshot' })).snapshot.peers.find(device => device.id === peer.id)?.battery == null, 30_000);
  console.log('Codes matched; both test endpoints approved pairing. Sending generated files and text in both directions.');
  const generated = Buffer.from(Array.from({ length: 256 * 1024 }, (_, i) => i % 251));
  const source = path.join(fixture, 'desktop-roundtrip.bin');
  await writeFile(source, generated);
  await rpc({ action: 'send_text', peerId: peer.id, text: 'OneConnect desktop integration', kind: 'text' });
  const transfer = await rpc({ action: 'send_file', peerId: peer.id, path: source });
  await waitFor('desktop outbound completion and Android inbound content', async () => {
    const snapshot = (await rpc({ action: 'snapshot' })).snapshot;
    return snapshot.transfers.find(job => job.id === transfer.result && job.status === 'complete')
      && snapshot.transfers.find(job => job.direction === 'receive' && job.status === 'complete')
      && snapshot.messages.some(message => message.text === 'OneConnect Android integration');
  });
  const result = await waitFor('Android integration report', async () => {
    const output = await runAdb('shell', 'run-as', 'app.oneconnect.android', 'cat', 'files/integration-result.json');
    return JSON.parse(output.stdout);
  });
  assert.equal(result.outboundFiles?.length, 2, 'The real Android SAF queue must deliver both selected files.');
  const expectedNames = ['android-roundtrip.bin', 'android-second.bin'];
  assert.deepEqual(result.outboundFiles.map(file => file.fileName).sort(), expectedNames.toSorted());
  for (const file of result.outboundFiles) {
    assert.equal(file.status, 'complete');
    assert.equal(file.totalBytes, generated.length);
    assert.equal(file.transferredBytes, generated.length);
    assert.equal(file.sha256, sha256(generated));
    const desktopReceived = await readFile(path.join(inbox, file.fileName));
    assert.equal(sha256(desktopReceived), sha256(generated));
  }
  assert.equal(result.outboundSha256, sha256(generated));
  assert.equal(result.inboundSha256, sha256(generated));
  assert.equal(result.outboundStatus, 'complete');
  assert.equal(result.outboundBytes, generated.length);
  assert.equal(result.inboundBytes, generated.length);
  assert(result.inboundTextReceived && result.inboundTextCorrect && result.inboundFileReceived && result.paired);
  assert.equal(result.inboundCollisionPreserved, true, 'Android must preserve the existing file and publish the incoming original separately.');
  assert.equal(result.batteryDefaultOff, true);
  assert.equal(result.batteryConsentVerified, true);
  assert.equal(result.connectionReceiptVerified, true, 'Android must validate the exact receipt peer, request and session before pairing.');
  assert.equal(result.qrDecodeVerified, true, 'Android must decode the actual Rust-generated QR modules.');
  assert.equal(result.invitationClaimVerified, true, 'The scanning repository must receive the acknowledged invitation session.');
  const phase4 = foldersAndResume ? await foldersAndResumeChecks(peer) : undefined;
  // Keep Android's engine alive until the desktop has received its final ACK
  // and independently verified both generated files and exact text.
  await writeFixtureMarker('test-controller-complete', 'complete');
  const instrumentCode = await Promise.race([instrumentDone, new Promise((_, reject) => {
    setTimeout(() => reject(new Error('Instrumentation did not finish')), 30_000).unref();
  })]);
  assert.equal(instrumentCode, 0);
  assert.match(instrumentOutput, /OK \(1 test\)/);
  const report = { passed: true, platform: process.platform, bytesPerFile: generated.length,
    desktopToAndroidFiles: 1, androidToDesktopFiles: 2, desktopToAndroidBytes: generated.length, androidToDesktopBytes: generated.length * 2,
    sha256: sha256(generated), matchingCodes: true, mutualApproval: true, androidSafQueueVerified: true, androidCollisionPreserved: true,
    androidBatteryOptInVerified: true, androidBatteryWithdrawalVerified: true, androidConnectionReceiptVerified: true,
    androidQrDecodeVerified: true, androidInvitationClaimVerified: true, android: result, ...(phase4 && { phase4 }), at: new Date().toISOString() };
  await writeFile(path.join(artifacts, 'result.json'), `${JSON.stringify(report, null, 2)}\n`);
  console.log(`PASS: Android ↔ desktop mutual pairing, encrypted text and three 256 KiB files, actual SAF queue and SHA-256 checked${phase4 ? '; a folder kept its structure and a cut-off 64 MiB file resumed intact' : ''}. Report: ${path.join(artifacts, 'result.json')}`);
} catch (error) {
  const safeError = error.message.replace(/oneconnect:\/\/pair\/v1#[A-Za-z0-9_-]+/g, '[invitation redacted]').replace(/\b\d{5} \d{5}\b/g, '[code redacted]');
  console.error(safeError);
  // No pairing codes or shared contents are written to diagnostics.
  const redact = output => output.replace(/oneconnect:\/\/pair\/v1#[A-Za-z0-9_-]+/g, '[invitation redacted]').replace(/ONECONNECT_PAIRING[^\r\n]*/g, '[pairing details redacted]').replace(/\b\d{5} \d{5}\b/g, '[code redacted]');
  // This device was explicitly selected and its app data cleared for generated
  // fixtures. Capture crash/system termination details before stopping the app.
  const deviceLogs = await Promise.all([
    runAdb('logcat', '-b', 'crash', '-d', '-t', '200').then(result => result.stdout).catch(error => `Crash log unavailable: ${error.message}`),
    runAdb('logcat', '-d', '-t', '300', '-s', 'ONECONNECT_TEST:I', 'AndroidRuntime:E', 'ActivityManager:I', 'libc:F', '*:S').then(result => result.stdout).catch(error => `Runtime log unavailable: ${error.message}`),
    runAdb('shell', 'dumpsys', 'activity', 'exit-info', 'app.oneconnect.android').then(result => result.stdout).catch(error => `Process exit history unavailable: ${error.message}`),
  ]);
  const safeOutput = redact(instrumentOutput);
  const finalSnapshot = await fixtureRpc(endpoint, { action: 'snapshot' }, { timeoutMs: 1_000 }).catch(() => undefined);
  const diagnostics = finalSnapshot?.snapshot ? {
    peers: finalSnapshot.snapshot.peers.map(peer => ({ paired: peer.paired, online: peer.online })),
    transfers: finalSnapshot.snapshot.transfers.map(job => ({ direction: job.direction, status: job.status, bytes: job.transferredBytes, total: job.totalBytes, error: job.error })),
    receivedMessages: finalSnapshot.snapshot.messages.length,
  } : { fixtureAvailable: false };
  const instrumentStatus = { finished: instrumentFinished, exitCode: instrumentExitCode, signal: instrumentSignal };
  await writeFile(path.join(artifacts, 'failure.txt'), `${safeError}\n${JSON.stringify({ instrumentation: instrumentStatus, desktop: diagnostics }, null, 2)}\n${safeOutput}\n${redact(deviceLogs.join('\n'))}\n${redact(daemonLog)}`);
  process.exitCode = error.retry ? 3 : 1;
} finally {
  instrument?.kill();
  daemon?.kill();
  if (reversed) await runAdb('reverse', '--remove', 'tcp:45454').catch(() => {});
  if (forwardPort) await runAdb('forward', '--remove', `tcp:${forwardPort}`).catch(() => {});
  await runAdb('shell', 'am', 'force-stop', 'app.oneconnect.android').catch(() => {});
  await delay(500);
  if (process.platform !== 'win32') {
    assert(path.dirname(path.resolve(storage)) === temporaryRoot);
    assert(path.basename(storage).startsWith('oc-peer-'));
    await rm(storage, { recursive: true, force: true, maxRetries: 3, retryDelay: 250 });
  }
  // Check the exact resolved target before removing generated identities and test content.
  assert(path.dirname(path.resolve(fixture)) === path.resolve(artifacts));
  await rm(fixture, { recursive: true, force: true, maxRetries: 3, retryDelay: 250 });
}
