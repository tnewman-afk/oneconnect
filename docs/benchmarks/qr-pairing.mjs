// SPDX-License-Identifier: GPL-3.0-only
// Release IPC/TLS fixture. Generated identities/content only; no personal profile.
import assert from 'node:assert/strict';
import { spawn, execFile } from 'node:child_process';
import { once } from 'node:events';
import { promisify } from 'node:util';
import { createHash } from 'node:crypto';
import { mkdir, mkdtemp, realpath, lstat, readFile, rm, writeFile } from 'node:fs/promises';
import { networkInterfaces, tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';
import { fixtureRpc } from '../../scripts/lib/fixture-ipc.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
assert(process.argv.length === 2, 'This fixture uses the repository-built release daemon only.');
const daemon = path.join(root, process.platform === 'win32' ? 'target/release/binaries/oneconnect-daemon.exe' : 'target/release/oneconnect-daemon');
const host = Object.values(networkInterfaces()).flat().find(address => address?.family === 'IPv4' && !address.internal
  && /^(10\.|192\.168\.|172\.(1[6-9]|2\d|3[01])\.)/.test(address.address))?.address;
assert(host, 'Connect to a private IPv4 network before running this fixture.');
const temporaryRoot = await realpath(tmpdir());
const fixture = await mkdtemp(path.join(temporaryRoot, 'oc-qr-'));
const children = [];
const peers = ['issuer', 'scanner'].map(name => ({ storage: path.join(fixture, name), inbox: path.join(fixture, `${name}-inbox`) }));
const endpoint = storage => process.platform === 'win32'
  ? `\\\\.\\pipe\\oneconnect-${createHash('sha256').update(storage.toLowerCase()).digest('hex').slice(0, 24)}`
  : path.join(storage, 'control.sock');
const sha256 = data => createHash('sha256').update(data).digest('hex');
async function wait(description, predicate, milliseconds = 10_000) {
  const deadline = performance.now() + milliseconds;
  while (performance.now() < deadline) {
    const value = await predicate();
    if (value) return value;
    await delay(25);
  }
  throw new Error(`Timed out: ${description}`);
}
let report;
try {
  for (const [index, peer] of peers.entries()) {
    await mkdir(peer.storage, { mode: 0o700 }); await mkdir(peer.inbox, { mode: 0o700 });
    const child = spawn(daemon, ['--storage-dir', peer.storage, '--receive-dir', peer.inbox,
      '--name', `Generated QR fixture ${index + 1}`, '--bind-address', host, '--port', '0'], { windowsHide: true, stdio: 'ignore' });
    children.push(child);
    let failed;
    child.on('error', error => { failed = error; });
    peer.rpc = request => fixtureRpc(endpoint(peer.storage), request, { timeoutMs: 25_000 });
    peer.snapshot = async () => (await peer.rpc({ action: 'snapshot' })).snapshot;
    peer.initial = await wait('fixture startup', async () => {
      if (failed) throw failed;
      return peer.snapshot().catch(() => undefined);
    });
  }
  const [issuer, scanner] = peers;
  const create = async () => (await issuer.rpc({ action: 'create_invitation', endpoints: [`${host}:${issuer.initial.localDevice.port}`] })).invitation;
  const claim = async code => (await scanner.rpc({ action: 'connect_invitation', payload: code.payload })).connection;
  const first = await create();
  const firstReceipt = await claim(first);
  const pending = await issuer.snapshot();
  assert.equal(firstReceipt.paired, false);
  assert.equal(pending.invitationMatch.invitationId, first.id);
  assert.equal(pending.invitationMatch.sessionId, firstReceipt.sessionId);
  assert.equal(pending.invitationMatch.peerId, scanner.initial.localDevice.id);
  assert.equal(pending.invitationMatch.active, true);
  assert.equal(pending.pairingRequests[0].approvedLocally, false);
  await assert.rejects(scanner.rpc({ action: 'send_text', peerId: issuer.initial.localDevice.id, text: 'Generated blocked text', kind: 'text' }));
  await issuer.rpc({ action: 'revoke_invitation', invitationId: first.id });
  await wait('revoked claim cleanup', async () => (await scanner.snapshot()).pairingRequests.length === 0);
  await assert.rejects(claim(first));
  const second = await create();
  const receipt = await claim(second);
  const snapshots = await Promise.all(peers.map(peer => peer.snapshot()));
  const requests = snapshots.map(snapshot => snapshot.pairingRequests.find(request => request.id === receipt.sessionId));
  assert(requests.every(Boolean));
  assert.equal(requests[0].verificationCode, requests[1].verificationCode);
  assert.equal(receipt.peerId, issuer.initial.localDevice.id);
  assert.equal(receipt.pairingRequestId, receipt.sessionId);
  await issuer.rpc({ action: 'approve_pairing', requestId: receipt.sessionId });
  await assert.rejects(issuer.rpc({ action: 'send_text', peerId: scanner.initial.localDevice.id, text: 'Still blocked', kind: 'text' }));
  await scanner.rpc({ action: 'approve_pairing', requestId: receipt.sessionId });
  await wait('both approvals', async () => (await Promise.all(peers.map(peer => peer.snapshot()))).every(snapshot => snapshot.peers.some(peer => peer.online && peer.paired)));
  await issuer.rpc({ action: 'revoke_invitation', invitationId: second.id });
  await scanner.rpc({ action: 'send_text', peerId: issuer.initial.localDevice.id, text: 'Generated QR round trip', kind: 'text' });
  await wait('approved text', async () => (await issuer.snapshot()).messages.some(message => message.text === 'Generated QR round trip'));
  const generated = Buffer.from(Array.from({ length: 4 * 1024 * 1024 }, (_, index) => index % 251));
  const source = path.join(fixture, 'qr-fixture.bin'); await writeFile(source, generated);
  const sent = await scanner.rpc({ action: 'send_file', peerId: issuer.initial.localDevice.id, path: source });
  await wait('verified file publication and final acknowledgement', async () => {
    const snapshots = await Promise.all(peers.map(peer => peer.snapshot()));
    return snapshots.every(snapshot => snapshot.transfers.some(transfer => transfer.id === sent.result && transfer.status === 'complete'));
  }, 30_000);
  assert.equal(sha256(await readFile(path.join(issuer.inbox, 'qr-fixture.bin'))), sha256(generated));
  for (const peer of peers) {
    const trust = await readFile(path.join(peer.storage, 'trusted.json'), 'utf8');
    const snapshot = JSON.stringify(await peer.snapshot());
    for (const code of [first, second]) {
      const secret = JSON.parse(Buffer.from(code.payload.split('#')[1], 'base64url')).secret;
      assert(!trust.includes(secret) && !trust.includes(code.payload));
      assert(!snapshot.includes(secret) && !snapshot.includes(code.payload));
    }
  }
  report = { passed: true, sourceRevision: (await promisify(execFile)('git', ['rev-parse', 'HEAD'], { cwd: root, windowsHide: true })).stdout.trim(),
    daemonSha256: sha256(await readFile(daemon)), atUtc: new Date().toISOString(), platform: process.platform,
    network: 'Two disposable release daemons on one host using an operational private IPv4 interface; discovery disabled. Address omitted.',
    exactInvitationReceipt: true, noImplicitApproval: true, protectedActionsBlocked: true, cancellationClosesPending: true,
    replayRejected: true, mutualApproval: true, pairedRevocationPreservesTrust: true, textRoundTrip: true,
    fileBytes: generated.length, fileSha256: sha256(generated), finalAcknowledgement: true, noSecretInTrustOrSnapshot: true,
    limitations: 'Same-host routing/IPC/TLS evidence. No QR camera, independent LAN computer, throughput ranking or physical Android claim.' };
} finally {
  await Promise.all(children.map(async child => {
    if (child.pid === undefined || child.exitCode !== null || child.signalCode !== null) return;
    const closed = once(child, 'close'); child.kill();
    await Promise.race([closed, delay(3_000, undefined, { ref: false }).then(() => { throw new Error('Fixture daemon did not stop'); })]);
  }));
  assert.equal((await lstat(fixture)).isSymbolicLink(), false);
  assert.equal(path.dirname(await realpath(fixture)).toLowerCase(), temporaryRoot.toLowerCase());
  assert(path.basename(fixture).startsWith('oc-qr-'));
  await rm(fixture, { recursive: true, force: true, maxRetries: 3, retryDelay: 250 });
}
report.fixtureDaemonsStopped = true; report.ownedTemporaryDataRemoved = true;
const output = path.join(root, '.artifacts', 'qr-release-runtime.json');
await writeFile(output, JSON.stringify(report, null, 2) + '\n');
console.log(`PASS: QR invitation receipts, cancellation, replay, both approvals and verified 4 MiB file. Report: ${output}`);
