// SPDX-License-Identifier: GPL-3.0-only
// Uses only disposable test identities and generated content. Never target a personal app install.
import assert from 'node:assert/strict';
import { spawn, execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { createHash } from 'node:crypto';
import { connect } from 'node:net';
import { mkdir, mkdtemp, readFile, writeFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const exec = promisify(execFile);
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const args = process.argv.slice(2);
const option = (name, fallback) => args.includes(name) ? args[args.indexOf(name) + 1] : fallback;
const adb = option('--adb', 'adb');
const serial = option('--serial', process.env.ANDROID_SERIAL);
assert(serial, 'Pass --serial for a dedicated emulator or disposable test device.');
assert(args.includes('--disposable-device'), 'This test clears app.oneconnect.android data. Pass --disposable-device only for a test device.');
const adbArgs = ['-s', serial];
const runAdb = (...parameters) => exec(adb, [...adbArgs, ...parameters], { timeout: 30_000, maxBuffer: 8 * 1024 * 1024, windowsHide: true });
const apk = option('--apk', path.join(root, 'apps/android/app/build/outputs/apk/debug/app-debug.apk'));
const testApk = option('--test-apk', path.join(root, 'apps/android/app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk'));
const daemonExe = option('--daemon', path.join(root, 'target/release', `oneconnect-daemon${process.platform === 'win32' ? '.exe' : ''}`));
const artifacts = path.join(root, '.artifacts', 'android-integration');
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

// The daemon is spawned here with a fresh private identity. This fixture IPC client
// must never be used as an application IPC client (the Rust client verifies peer credentials).
const endpoint = process.platform === 'win32'
  ? `\\\\.\\pipe\\oneconnect-${sha256(storage.toLowerCase()).slice(0, 24)}`
  : path.join(storage, 'control.sock');
function rpc(request) {
  return new Promise((resolve, reject) => {
    const socket = connect(endpoint);
    let bytes = Buffer.alloc(0);
    socket.setTimeout(10_000, () => socket.destroy(new Error('Fixture IPC timeout')));
    socket.on('error', reject);
    socket.on('connect', () => {
      const data = Buffer.from(JSON.stringify(request));
      const size = Buffer.alloc(4); size.writeUInt32BE(data.length);
      socket.write(Buffer.concat([size, data]));
    });
    socket.on('data', chunk => {
      bytes = Buffer.concat([bytes, chunk]);
      if (bytes.length < 4) return;
      const size = bytes.readUInt32BE();
      if (size > 2 * 1024 * 1024) { socket.destroy(new Error('Invalid fixture IPC frame')); return; }
      if (bytes.length < 4 + size) return;
      socket.end();
      try {
        const result = JSON.parse(bytes.subarray(4, 4 + size));
        assert(result.ok, result.error || 'Fixture command failed');
        resolve(result);
      } catch (error) { reject(error); }
    });
  });
}
async function waitFor(description, fn, timeout = 120_000) {
  const deadline = Date.now() + timeout;
  let lastError;
  while (Date.now() < deadline) {
    try { const value = await fn(); if (value) return value; } catch (error) { lastError = error; }
    await delay(250);
  }
  throw new Error(`Timed out: ${description}${lastError ? ` (${lastError.message})` : ''}`);
}

let daemon;
let instrument;
let instrumentOutput = '';
let instrumentDone;
let daemonLog = '';
try {
  daemon = spawn(daemonExe, ['--storage-dir', storage, '--receive-dir', inbox, '--name', 'Desktop integration fixture', '--bind-address', '127.0.0.1', '--port', '45454'], { windowsHide: true });
  daemon.on('error', error => { daemonLog += error.message; });
  daemon.stderr.on('data', bytes => { daemonLog += bytes; });
  await waitFor('desktop fixture start', () => rpc({ action: 'snapshot' }), 30_000);
  console.log('Desktop fixture ready. Installing the debug app and test APK on the disposable device.');
  await runAdb('install', '-r', apk);
  await runAdb('install', '-r', testApk);
  await runAdb('shell', 'pm', 'clear', 'app.oneconnect.android');
  await runAdb('reverse', 'tcp:45454', 'tcp:45454');
  await runAdb('logcat', '-c');
  instrument = spawn(adb, [...adbArgs, 'shell', 'am', 'instrument', '-w', '-r', '-e', 'class', 'app.oneconnect.android.NativeIntegrationTest#localPeerRoundTrip', '-e', 'peerAddress', '127.0.0.1:45454', '-e', 'bidirectional', 'true', 'app.oneconnect.android.test/androidx.test.runner.AndroidJUnitRunner'], { windowsHide: true });
  instrument.stdout.on('data', bytes => { instrumentOutput += bytes; });
  instrument.stderr.on('data', bytes => { instrumentOutput += bytes; });
  instrumentDone = new Promise((resolve, reject) => { instrument.on('error', reject); instrument.on('exit', resolve); });
  // Approval is possible only after the two independent endpoints report the same fresh code.
  const approval = await waitFor('matching Android and desktop verification codes', async () => {
    const snapshot = (await rpc({ action: 'snapshot' })).snapshot;
    const logs = (await runAdb('logcat', '-d', '-s', 'ONECONNECT_TEST:I', '*:S')).stdout;
    const match = logs.match(/ONECONNECT_PAIRING (\{[^\r\n]+\})/);
    if (!match || !snapshot.pairingRequests.length) return;
    const androidRequest = JSON.parse(match[1]);
    const desktopRequest = snapshot.pairingRequests[0];
    assert.equal(androidRequest.peerId, snapshot.localDevice.id);
    assert.equal(androidRequest.code, desktopRequest.verificationCode, 'Pairing codes must match before approval');
    assert.match(androidRequest.code, /^\d{5} \d{5}$/);
    return { androidRequest, desktopRequest };
  });
  const approvalWriter = spawn(adb, [...adbArgs, 'shell', "run-as app.oneconnect.android sh -c 'cat > files/test-approved-code'"], { windowsHide: true });
  const approvalWritten = new Promise((resolve, reject) => { approvalWriter.on('error', reject); approvalWriter.on('exit', code => code === 0 ? resolve() : reject(new Error('Could not write fixture approval'))); });
  approvalWriter.stdin.end(approval.androidRequest.code);
  await approvalWritten;
  await rpc({ action: 'approve_pairing', requestId: approval.desktopRequest.id });
  const peer = await waitFor('mutually paired Android peer', async () => (await rpc({ action: 'snapshot' })).snapshot.peers.find(peer => peer.paired && peer.online));
  await waitFor('Android receiver ready', async () => (await runAdb('logcat', '-d', '-s', 'ONECONNECT_TEST:I', '*:S')).stdout.includes('ONECONNECT_READY'));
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
  const desktopReceived = await readFile(path.join(inbox, 'android-roundtrip.bin'));
  assert.equal(sha256(desktopReceived), sha256(generated));
  assert.equal(result.outboundSha256, sha256(generated));
  assert.equal(result.inboundSha256, sha256(generated));
  assert.equal(result.outboundStatus, 'complete');
  assert.equal(result.outboundBytes, generated.length);
  assert.equal(result.inboundBytes, generated.length);
  assert(result.inboundTextReceived && result.inboundTextCorrect && result.inboundFileReceived && result.paired);
  const instrumentCode = await Promise.race([instrumentDone, delay(30_000).then(() => { throw new Error('Instrumentation did not finish'); })]);
  assert.equal(instrumentCode, 0);
  assert.match(instrumentOutput, /OK \(1 test\)/);
  const report = { passed: true, platform: process.platform, bytesEachDirection: generated.length, sha256: sha256(generated), matchingCodes: true, mutualApproval: true, android: result, at: new Date().toISOString() };
  await writeFile(path.join(artifacts, 'result.json'), `${JSON.stringify(report, null, 2)}\n`);
  console.log(`PASS: Android ↔ desktop mutual pairing, encrypted text and 256 KiB files, SHA-256 checked in both directions. Report: ${path.join(artifacts, 'result.json')}`);
} catch (error) {
  console.error(error.message);
  // No pairing codes or shared contents are written to diagnostics.
  const safeOutput = instrumentOutput.replace(/ONECONNECT_PAIRING[^\r\n]*/g, '[pairing details redacted]');
  await writeFile(path.join(artifacts, 'failure.txt'), `${error.message}\n${daemonLog}\n${safeOutput}`);
  process.exitCode = 1;
} finally {
  instrument?.kill();
  daemon?.kill();
  await runAdb('reverse', '--remove', 'tcp:45454').catch(() => {});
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
