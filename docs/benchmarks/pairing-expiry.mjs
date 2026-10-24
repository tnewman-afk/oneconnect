// SPDX-License-Identifier: GPL-3.0-only
// Two disposable release daemons; no user profile, trust approval or clock changes.
import assert from 'node:assert/strict';
import { spawn, execFile } from 'node:child_process';
import { once } from 'node:events';
import { promisify } from 'node:util';
import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { mkdir, mkdtemp, realpath, lstat, stat, rm, writeFile } from 'node:fs/promises';
import { cpus, release, tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';
import { fixtureRpc } from '../../scripts/lib/fixture-ipc.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const options = process.argv.slice(2);
assert(options.length === 0 || (options.length === 2 && options[0] === '--daemon'), 'Use --daemon BUILT_LOCAL_PATH.');
const daemonPath = options.length ? path.resolve(root, options[1])
  : path.join(root, 'target/release', process.platform === 'win32' ? 'binaries/oneconnect-daemon.exe' : 'oneconnect-daemon');
const output = path.join(root, '.artifacts/benchmarks', `${process.platform}-pairing-expiry.json`);
const temporaryRoot = await realpath(tmpdir());
const fixture = await mkdtemp(path.join(temporaryRoot, 'oc-expiry-'));
const abort = new AbortController();
const signalHandlers = ['SIGINT', 'SIGTERM'].map(signal => {
  const handler = () => abort.abort(new Error(`Interrupted by ${signal}`));
  process.on(signal, handler);
  return [signal, handler];
});
const children = [];
const peers = ['a', 'b'].map(name => ({ storage: path.join(fixture, name), inbox: path.join(fixture, `inbox-${name}`) }));
const endpoint = storage => process.platform === 'win32'
  ? `\\\\.\\pipe\\oneconnect-${createHash('sha256').update(storage.toLowerCase()).digest('hex').slice(0, 24)}`
  : path.join(storage, 'control.sock');
async function wait(description, condition, milliseconds) {
  const until = performance.now() + milliseconds;
  let lastError;
  while (performance.now() < until) {
    abort.signal.throwIfAborted();
    try { const result = await condition(); if (result) return result; }
    catch (error) { lastError = error; }
    await delay(50, undefined, { signal: abort.signal });
  }
  throw new Error(`Timed out: ${description}${lastError ? ` (${lastError.message})` : ''}`);
}
let report;
try {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(daemonPath)) hash.update(chunk);
  const daemonSha256 = hash.digest('hex');
  const revision = (await promisify(execFile)('git', ['rev-parse', 'HEAD'], { cwd: root, windowsHide: true })).stdout.trim();
  for (const [index, peer] of peers.entries()) {
    await mkdir(peer.storage, { mode: 0o700 });
    await mkdir(peer.inbox, { mode: 0o700 });
    const child = spawn(daemonPath, ['--storage-dir', peer.storage, '--receive-dir', peer.inbox,
      '--name', `Expiry fixture ${index + 1}`, '--bind-address', '127.0.0.1', '--port', '0'],
    { windowsHide: true, stdio: 'ignore' });
    children.push(child);
    let startError;
    child.on('error', error => { startError = error; });
    peer.rpc = request => fixtureRpc(endpoint(peer.storage), request, { timeoutMs: 2_000 });
    peer.initial = await wait('daemon startup', async () => {
      if (startError) throw startError;
      return (await peer.rpc({ action: 'snapshot' })).snapshot;
    }, 20_000);
  }
  const started = performance.now();
  const connected = await peers[0].rpc({ action: 'connect', address: `127.0.0.1:${peers[1].initial.localDevice.port}` });
  const initial = await wait('both exact pending requests', async () => {
    const snapshots = await Promise.all(peers.map(async peer => (await peer.rpc({ action: 'snapshot' })).snapshot));
    return snapshots.every(snapshot => snapshot.pairingRequests.length === 1) ? snapshots : undefined;
  }, 5_000);
  assert.equal(connected.connection.peerId, peers[1].initial.localDevice.id);
  assert.equal(connected.connection.pairingRequestId, initial[0].pairingRequests[0].id);
  assert.equal(connected.connection.sessionId, initial[0].pairingRequests[0].id);
  assert.equal(connected.connection.paired, false);
  assert.equal(initial[0].pairingRequests[0].verificationCode, initial[1].pairingRequests[0].verificationCode);
  const requests = initial.map(snapshot => snapshot.pairingRequests[0].id);
  await assert.rejects(peers[0].rpc({ action: 'send_text', peerId: peers[1].initial.localDevice.id, text: 'Generated blocked text', kind: 'text' }));
  console.log('Both real TLS peers are pending, codes match, protected text is blocked. Waiting for the actual 120-second deadline.');
  let lastBothPendingSeconds = 0;
  let expiredSeconds;
  while (performance.now() - started < 135_000) {
    abort.signal.throwIfAborted();
    const snapshots = await Promise.all(peers.map(async peer => (await peer.rpc({ action: 'snapshot' })).snapshot));
    const elapsed = (performance.now() - started) / 1000;
    for (const [index, snapshot] of snapshots.entries()) {
      assert(snapshot.peers.every(peer => !peer.paired));
      assert.equal(snapshot.messages.length, 0);
      assert(snapshot.pairingRequests.every(request => request.id === requests[index] && !request.approvedLocally));
    }
    if (snapshots.every(snapshot => snapshot.pairingRequests.length === 0 && snapshot.peers.every(peer => !peer.online))) {
      expiredSeconds = elapsed;
      break;
    }
    if (snapshots.every(snapshot => snapshot.pairingRequests.length === 1)) lastBothPendingSeconds = elapsed;
    await delay(1_000, undefined, { signal: abort.signal });
  }
  assert(expiredSeconds >= 119 && expiredSeconds < 135, 'Expected consent expiry, not the 75-second idle timeout.');
  assert(lastBothPendingSeconds >= 118, 'Both endpoints must remain pending near the actual deadline.');
  for (const [index, peer] of peers.entries()) {
    await assert.rejects(peer.rpc({ action: 'approve_pairing', requestId: requests[index] }), /Pairing request expired/);
    await assert.rejects(stat(path.join(peer.storage, 'trusted.json')), error => error.code === 'ENOENT');
  }
  report = { passed: true, sourceRevision: revision, atUtc: new Date().toISOString(), platform: process.platform,
    osRelease: release(), cpu: cpus()[0]?.model, daemonSha256, network: 'Two disposable same-host IPv4 loopback release daemons; discovery disabled',
    matchingCodes: true, exactReceipt: true, protectedTextRejected: true, noApprovalRecorded: true,
    lastBothPendingSeconds, observedExpirySeconds: expiredSeconds, lateApprovalRejected: true, noTrustFileSaved: true,
    limitations: 'One release-process sample, with one-second snapshot polling. Does not change the system clock or test physical-device suspend; unit tests exercise the monotonic boundary and partial frames.' };
} finally {
  await Promise.all(children.map(async child => {
    if (child.pid === undefined || child.exitCode !== null || child.signalCode !== null) return;
    const closed = once(child, 'close');
    child.kill();
    await Promise.race([closed, delay(3_000, undefined, { ref: false }).then(() => { throw new Error('Fixture daemon did not confirm exit'); })]);
  }));
  assert.equal((await lstat(fixture)).isSymbolicLink(), false);
  assert.equal(path.dirname(await realpath(fixture)).toLowerCase(), temporaryRoot.toLowerCase());
  assert(path.basename(fixture).startsWith('oc-expiry-'));
  await rm(fixture, { recursive: true, force: true, maxRetries: 3, retryDelay: 250 });
  for (const [signal, handler] of signalHandlers) process.removeListener(signal, handler);
}
report.fixtureDaemonsStopped = true;
report.ownedTemporaryDataRemoved = true;
await mkdir(path.dirname(output), { recursive: true });
await writeFile(output, `${JSON.stringify(report, null, 2)}\n`);
console.log(`PASS: real pairing expired after ${report.observedExpirySeconds.toFixed(3)} seconds; late approvals rejected, no trust saved, fixture cleaned. Report: ${output}`);
