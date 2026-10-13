// SPDX-License-Identifier: GPL-3.0-only
// Disposable loopback peer for exercising the actual desktop native file picker.
// It never controls the UI or reads the user's OneConnect IPC endpoint.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { mkdir, mkdtemp, open, readFile, rename, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { fixtureRpc } from '../../scripts/lib/fixture-ipc.mjs';

assert.equal(process.platform, 'win32', 'This desktop UI fixture currently targets Windows.');
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const temporaryRoot = path.resolve(tmpdir());
const fixture = await mkdtemp(path.join(temporaryRoot, 'oc-ui-'));
const storage = path.join(fixture, 'state');
const inbox = path.join(fixture, 'inbox');
const approval = path.join(fixture, 'approved-code');
const artifacts = path.join(root, '.artifacts/windows-native-queue');
const daemonPath = path.join(root, 'target/release/binaries/oneconnect-daemon.exe');
const runId = randomUUID();
const startedAt = new Date().toISOString();
const abort = new AbortController();
let interruptedSignal;
const signalHandlers = ['SIGINT', 'SIGTERM'].map(signal => {
  const handler = () => {
    interruptedSignal ??= signal;
    abort.abort(new Error(`Interrupted by ${signal}`));
  };
  process.on(signal, handler);
  return [signal, handler];
});
const endpoint = `\\\\.\\pipe\\oneconnect-${createHash('sha256').update(storage.toLowerCase()).digest('hex').slice(0, 24)}`;
const rpc = request => fixtureRpc(endpoint, request, { timeoutMs: 2_000 });
const digest = async file => {
  const hash = createHash('sha256');
  for await (const bytes of createReadStream(file)) {
    abort.signal.throwIfAborted();
    hash.update(bytes);
  }
  return hash.digest('hex');
};
let stage = 'setup';
let daemonClosed = false;
let daemonExit;
async function wait(description, condition, timeout = 300_000) {
  stage = description;
  const deadline = Date.now() + timeout;
  while (Date.now() < deadline) {
    abort.signal.throwIfAborted();
    if (daemonClosed) throw new Error('Fixture daemon exited before verification completed');
    const result = await condition();
    abort.signal.throwIfAborted();
    if (result) return result;
    await pause(200, undefined, { signal: abort.signal });
  }
  throw new Error(`Timed out: ${description}`);
}
async function saveReceipt(report) {
  const temporaryReceipt = path.join(artifacts, `result-${runId}.tmp`);
  await writeFile(temporaryReceipt, `${JSON.stringify(report, null, 2)}\n`);
  await rename(temporaryReceipt, path.join(artifacts, 'result.json'));
}
let daemon;
let daemonClose;
let comparisonCode;
let successReport;
let failure;
const safeError = error => String(error?.message ?? error)
  .replaceAll(fixture, '<fixture>')
  .replaceAll(comparisonCode || '\u0000', '[redacted]')
  .replace(/\b\d{5}\s?\d{5}\b/g, '[redacted]')
  .slice(0, 2_000);
try {
  await mkdir(artifacts, { recursive: true });
  // A new attempt must never leave an older PASS looking like its result.
  await saveReceipt({ passed: false, outcome: 'running', runId, startedAt });
  await mkdir(storage); await mkdir(inbox);
  stage = 'generate sources';
  const sources = [];
  for (const [index, name] of ['queue-first.bin', 'queue-second.bin'].entries()) {
    const source = path.join(fixture, name);
    const file = await open(source, 'wx');
    const buffer = Buffer.from(Array.from({ length: 64 * 1024 }, (_, i) => (i + index * 17) % 251));
    const size = 64 * 1024 * 1024;
    try {
      for (let offset = 0; offset < size; offset += buffer.length) {
        abort.signal.throwIfAborted();
        await file.writeFile(buffer);
      }
    }
    finally { await file.close(); }
    sources.push({ name, path: source, bytes: size, sha256: await digest(source) });
  }
  // Record the executable before launch; a later rebuild must not change the receipt.
  const daemonSha256 = await digest(daemonPath);
  abort.signal.throwIfAborted();
  daemon = spawn(daemonPath, ['--storage-dir', storage, '--receive-dir', inbox, '--name', 'Desktop queue fixture', '--bind-address', '127.0.0.1', '--port', '0'], { windowsHide: true, stdio: ['ignore', 'ignore', 'pipe'] });
  daemonClose = new Promise(resolve => daemon.once('close', (code, signal) => {
    daemonClosed = true;
    daemonExit = { code, signal };
    resolve(true);
  }));
  let startError;
  daemon.on('error', error => { startError = error; });
  daemon.stderr.on('data', () => {});
  const snapshot = await wait('fixture startup', async () => {
    if (startError) throw startError;
    return rpc({ action: 'snapshot' }).then(response => response.snapshot).catch(() => undefined);
  }, 20_000);
  console.log(JSON.stringify({ address: `127.0.0.1:${snapshot.localDevice.port}`, peerId: snapshot.localDevice.id,
    sources: sources.map(source => source.path), approvalMarker: approval }, null, 2));
  const request = await wait('desktop UI pairing request', async () => (await rpc({ action: 'snapshot' })).snapshot.pairingRequests[0]);
  comparisonCode = request.verificationCode;
  // Print once for comparison with the real desktop UI; never save the fresh code.
  console.log(`Fixture comparison code: ${request.verificationCode}`);
  await wait('operator comparison marker', async () => (await readFile(approval, 'utf8').catch(() => '')).trim() === request.verificationCode, 100_000);
  await rpc({ action: 'approve_pairing', requestId: request.id });
  await rm(approval, { force: true });
  await wait('mutual approval', async () => (await rpc({ action: 'snapshot' })).snapshot.peers.some(peer => peer.id === request.peerId && peer.paired && peer.online));
  console.log('Paired. Select the two generated files through OneConnect’s native chooser.');
  const received = await wait('two generated native-picker transfers', async () => {
    const snapshot = (await rpc({ action: 'snapshot' })).snapshot;
    const jobs = sources.map(source => snapshot.transfers.find(job => job.peerId === request.peerId && job.fileName === source.name && job.direction === 'receive' && job.status === 'complete'));
    return jobs.every(Boolean) ? jobs : undefined;
  });
  stage = 'verify received bytes';
  for (const source of sources) {
    const job = received.find(job => job.fileName === source.name);
    assert.equal(job.totalBytes, source.bytes);
    assert.equal(job.transferredBytes, source.bytes);
    assert.equal(await digest(path.join(inbox, job.fileName)), source.sha256);
  }
  successReport = { passed: true, outcome: 'passed', runId, startedAt, at: new Date().toISOString(), platform: 'win32', network: 'same-host IPv4 loopback',
    daemonSha256, files: sources.map(({ name, bytes, sha256 }) => ({ name, bytes, sha256 })),
    verifiedBytes: sources.reduce((sum, source) => sum + source.bytes, 0),
    limitations: 'The operator drives the real desktop UI and compares its code. This controller verifies its own peer and received bytes; it does not automate or infer desktop UI actions.' };
} catch (error) {
  failure = error;
  process.exitCode = interruptedSignal === 'SIGINT' ? 130 : interruptedSignal === 'SIGTERM' ? 143 : 1;
  console.error(`FAIL (${stage}): ${safeError(error)}`);
} finally {
  const cleanup = { daemonStopped: !daemon, fixtureRemoved: false, errors: [] };
  try {
    if (daemon) {
      if (!daemonClosed && daemon.pid !== undefined) daemon.kill();
      let timer;
      cleanup.daemonStopped = daemonClosed || await Promise.race([
        daemonClose,
        new Promise(resolve => { timer = setTimeout(() => resolve(false), 3_000); }),
      ]);
      clearTimeout(timer);
      if (!cleanup.daemonStopped) {
        // Do not hold this controller open forever or remove storage used by a live child.
        daemon.unref();
        daemon.stderr.destroy();
        throw new Error('Fixture daemon did not stop within 3 seconds; private fixture retained');
      }
    }
    assert.equal(path.dirname(path.resolve(fixture)), temporaryRoot);
    assert(path.basename(fixture).startsWith('oc-ui-'));
    await rm(fixture, { recursive: true, force: true, maxRetries: 3, retryDelay: 250 });
    cleanup.fixtureRemoved = true;
  } catch (error) {
    cleanup.errors.push(safeError(error));
    failure ??= error;
    process.exitCode ||= 1;
    console.error(`Fixture cleanup failed: ${safeError(error)}`);
  }
  const report = !failure && successReport
    ? { ...successReport, cleanup }
    : { passed: false, outcome: interruptedSignal ? 'interrupted' : 'failed', runId, startedAt,
        at: new Date().toISOString(), stage, error: safeError(failure ?? new Error('Verification did not complete')),
        transferVerificationPassed: Boolean(successReport), daemonExit, cleanup };
  try {
    await saveReceipt(report);
    if (report.passed) console.log('PASS: both 64 MiB native-picker files received with independently matching SHA-256.');
  } catch (error) {
    process.exitCode ||= 1;
    console.error(`Could not save fixture receipt: ${safeError(error)}`);
  }
  for (const [signal, handler] of signalHandlers) process.off(signal, handler);
}
