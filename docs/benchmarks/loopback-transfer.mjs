// SPDX-License-Identifier: GPL-3.0-only
// Reproducible benchmark: two disposable real daemons, generated data, loopback only.
import assert from 'node:assert/strict';
import { spawn, execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { mkdir, mkdtemp, open, rm, writeFile } from 'node:fs/promises';
import { cpus, release, tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { fixtureRpc } from '../../scripts/lib/fixture-ipc.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const args = process.argv.slice(2);
const daemonOption = args.indexOf('--daemon');
assert(daemonOption === -1 || (args[daemonOption + 1] && !args[daemonOption + 1].startsWith('--')), 'Pass a built local daemon path after --daemon.');
const temporaryRoot = path.resolve(tmpdir());
const fixture = await mkdtemp(path.join(temporaryRoot, 'oc-bench-'));
const daemonPath = daemonOption === -1
  ? path.join(root, 'target/release', `oneconnect-daemon${process.platform === 'win32' ? '.exe' : ''}`)
  : path.resolve(root, args[daemonOption + 1]);
const output = path.join(root, '.artifacts/benchmarks', `${process.platform}-loopback-transfer.json`);
const delay = ms => new Promise(resolve => setTimeout(resolve, ms));
const digest = async file => {
  const hash = createHash('sha256');
  for await (const bytes of createReadStream(file)) hash.update(bytes);
  return hash.digest('hex');
};
const endpoint = storage => process.platform === 'win32'
  ? `\\\\.\\pipe\\oneconnect-${createHash('sha256').update(storage.toLowerCase()).digest('hex').slice(0, 24)}`
  : path.join(storage, 'control.sock');
const peers = ['a', 'b'].map(name => ({ storage: path.join(fixture, name), inbox: path.join(fixture, `inbox-${name}`) }));
const processes = [];
async function wait(description, condition, timeout = 120_000) {
  const deadline = Date.now() + timeout;
  let lastError;
  while (Date.now() < deadline) {
    try { const value = await condition(); if (value) return value; } catch (error) { lastError = error; }
    await delay(50);
  }
  throw new Error(`Timed out: ${description}${lastError ? ` (${lastError.message})` : ''}`);
}
try {
  await mkdir(path.dirname(output), { recursive: true });
  const daemonSha256 = await digest(daemonPath);
  // A 64 KiB buffer generates 64 MiB without allocating the whole source.
  const bytes = 64 * 1024 * 1024;
  const source = path.join(fixture, 'generated-64m.bin');
  const buffer = Buffer.from(Array.from({ length: 64 * 1024 }, (_, i) => i % 251));
  const sourceFile = await open(source, 'wx');
  try {
    for (let offset = 0; offset < bytes; offset += buffer.length) await sourceFile.writeFile(buffer);
  } finally { await sourceFile.close(); }
  const expectedHash = await digest(source);
  for (const [index, peer] of peers.entries()) {
    await mkdir(peer.storage, { mode: 0o700 });
    await mkdir(peer.inbox, { mode: 0o700 });
    const child = spawn(daemonPath, ['--storage-dir', peer.storage, '--receive-dir', peer.inbox,
      '--name', `Benchmark ${index + 1}`, '--bind-address', '127.0.0.1', '--port', '0'], { windowsHide: true, stdio: ['ignore', 'ignore', 'pipe'] });
    processes.push(child);
    child.stderr.on('data', () => {});
    let startError;
    child.on('error', error => { startError = error; });
    peer.rpc = request => fixtureRpc(endpoint(peer.storage), request, { timeoutMs: 2_000 });
    peer.initial = await wait('fixture startup', async () => {
      if (startError) throw startError;
      return (await peer.rpc({ action: 'snapshot' })).snapshot;
    }, 20_000);
  }
  const [sender, receiver] = peers;
  await sender.rpc({ action: 'connect', address: `127.0.0.1:${receiver.initial.localDevice.port}` });
  const requests = await wait('both pairing requests', async () => {
    const snapshots = await Promise.all(peers.map(async peer => (await peer.rpc({ action: 'snapshot' })).snapshot));
    return snapshots.every(snapshot => snapshot.pairingRequests.length === 1) ? snapshots.map(snapshot => snapshot.pairingRequests[0]) : undefined;
  });
  assert.equal(requests[0].verificationCode, requests[1].verificationCode, 'Independent fixture codes must match.');
  await sender.rpc({ action: 'approve_pairing', requestId: requests[0].id });
  await receiver.rpc({ action: 'approve_pairing', requestId: requests[1].id });
  await wait('mutual approval', async () => {
    const snapshots = await Promise.all(peers.map(async peer => (await peer.rpc({ action: 'snapshot' })).snapshot));
    return snapshots.every(snapshot => snapshot.peers.some(peer => peer.paired && peer.online));
  });
  const started = performance.now();
  const sent = await sender.rpc({ action: 'send_file', peerId: receiver.initial.localDevice.id, path: source });
  const completed = await wait('sender completion', async () => {
    const snapshot = (await sender.rpc({ action: 'snapshot' })).snapshot;
    const job = snapshot.transfers.find(job => job.id === sent.result);
    return job && ['complete', 'failed', 'cancelled'].includes(job.status) ? job : undefined;
  });
  const seconds = (performance.now() - started) / 1000;
  assert.equal(completed.status, 'complete', completed.error || 'Generated transfer must complete');
  const received = (await receiver.rpc({ action: 'snapshot' })).snapshot.transfers.find(job => job.id === sent.result);
  assert.equal(received?.status, 'complete');
  assert.equal(received.totalBytes, bytes);
  assert.equal(await digest(path.join(receiver.inbox, received.fileName)), expectedHash);
  let pairedIdle;
  if (process.argv.includes('--paired-idle')) {
    assert.equal(process.platform, 'win32', 'The current paired-idle sampler uses Windows process counters.');
    console.log('Sampling one owned, paired release daemon for 30 seconds; UI and discovery are off.');
    const sampled = await promisify(execFile)('powershell.exe', ['-NoProfile', '-File',
      path.join(root, 'docs/benchmarks/windows-process-sample.ps1'), '-ProcessId', String(processes[0].pid),
      '-ExpectedExecutable', daemonPath, '-Seconds', '30'], { windowsHide: true, timeout: 45_000 });
    pairedIdle = JSON.parse(sampled.stdout);
    const snapshots = await Promise.all(peers.map(async peer => (await peer.rpc({ action: 'snapshot' })).snapshot));
    assert(snapshots.every(snapshot => snapshot.peers.some(peer => peer.paired && peer.online)), 'The measured endpoints must remain paired and online.');
  }
  const revision = (await promisify(execFile)('git', ['rev-parse', 'HEAD'], { cwd: root, windowsHide: true })).stdout.trim();
  const report = { passed: true, commit: revision, at: new Date().toISOString(), platform: process.platform, osRelease: release(),
    cpu: cpus()[0]?.model, daemonSha256, bytes, seconds, mebibytesPerSecond: bytes / 1024 / 1024 / seconds,
    sha256: expectedHash, verified: true, network: 'same-host IPv4 loopback; no discovery',
    measurement: 'One 64 MiB transfer, including sender prehash, TLS, receiver flush/publication and 50 ms completion polling; fixture generation and independent verification excluded.',
    limitations: 'Single warm local sample. Disk cache, same-host networking and hardware affect the result; no real-LAN, Android throughput, cold-disk or comparative claim.' };
  await writeFile(output, `${JSON.stringify(report, null, 2)}\n`);
  if (pairedIdle) {
    const idleReport = { passed: true, commit: revision, at: new Date().toISOString(), platform: process.platform,
      osRelease: release(), cpu: cpus()[0]?.model, daemonSha256: report.daemonSha256,
      scenario: 'One release daemon with one mutually approved online peer, UI closed, after a generated file transfer; loopback-only listener, mDNS disabled.',
      ...pairedIdle, limitations: 'Single warm same-host sample with discovery disabled. CPU counters are quantized; a zero observed delta does not establish zero CPU work. Excludes desktop/WebView, LAN discovery, physical devices and Android battery.' };
    const idleOutput = path.join(path.dirname(output), 'windows-paired-idle.json');
    await writeFile(idleOutput, `${JSON.stringify(idleReport, null, 2)}\n`);
    console.log(`Paired idle: ${pairedIdle.averageWorkingSetMiB.toFixed(2)} MiB average, ${pairedIdle.cpuPercentOfOneCore.toFixed(4)}% of one CPU core. Report: ${idleOutput}`);
  }
  console.log(`PASS: 64 MiB real TLS transfer, exact SHA-256, ${seconds.toFixed(3)} s (${report.mebibytesPerSecond.toFixed(2)} MiB/s).`);
  console.log(`Report: ${output}`);
} finally {
  await Promise.all(processes.map(child => new Promise(resolve => {
    if (child.exitCode !== null || child.pid === undefined) { resolve(); return; }
    child.once('close', resolve);
    child.kill();
    setTimeout(resolve, 3_000).unref();
  })));
  // Exact owned temporary target, verified before recursive cleanup on Windows.
  assert.equal(path.dirname(path.resolve(fixture)), temporaryRoot);
  assert(path.basename(fixture).startsWith('oc-bench-'));
  await rm(fixture, { recursive: true, force: true, maxRetries: 3, retryDelay: 250 });
}
