// Live check for Bluetooth pairing (plan §14, 4.11): a fresh desktop identity,
// bound to loopback so it has no network path, adds a phone over Bluetooth only.
// Needs: a release daemon, the phone paired with this PC in system Bluetooth
// settings, OneConnect running on the phone with Bluetooth on, and adb to approve
// the phone's side. Pass --disposable-device: the phone gets a new paired PC,
// which this script forgets again at the end.
import assert from 'node:assert/strict';
import { spawn, execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdir, mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { promisify } from 'node:util';
import { fileURLToPath } from 'node:url';
import { fixtureRpc } from './lib/fixture-ipc.mjs';

const exec = promisify(execFile);
const args = process.argv.slice(2);
const option = (name, fallback) => { const i = args.indexOf(name); return i >= 0 ? args[i + 1] : fallback; };
const root = path.resolve(fileURLToPath(new URL('..', import.meta.url)));
const adb = option('--adb', 'adb');
const serial = option('--serial', process.env.ANDROID_SERIAL);
const phoneName = option('--phone', 'Xiaomi');
assert(serial, 'Pass --serial for the phone.');
assert(args.includes('--disposable-device'), 'This adds and then forgets a test PC on the phone. Pass --disposable-device.');
const daemonExe = option('--daemon', path.join(root, 'target/release', `oneconnect-daemon${process.platform === 'win32' ? '.exe' : ''}`));
const delay = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const runAdb = (...parameters) => exec(adb, ['-s', serial, ...parameters], { timeout: 30_000, maxBuffer: 8 * 1024 * 1024, windowsHide: true });

const fixture = await mkdtemp(path.join(tmpdir(), 'oc-bt-'));
const storage = path.join(fixture, 'state');
await mkdir(storage, { recursive: true });
const endpoint = process.platform === 'win32'
  ? `\\\\.\\pipe\\oneconnect-${createHash('sha256').update(storage.toLowerCase()).digest('hex').slice(0, 24)}`
  : path.join(storage, 'control.sock');
const rpc = (request) => fixtureRpc(endpoint, request, { timeoutMs: 15_000 });
const daemon = spawn(daemonExe, ['--storage-dir', storage, '--receive-dir', path.join(fixture, 'inbox'), '--bind-address', '127.0.0.1', '--port', '45471', '--name', 'Bluetooth Test PC'], { stdio: 'ignore', windowsHide: true });
async function waitFor(what, check, ms = 60_000) {
  const until = Date.now() + ms;
  for (;;) {
    const value = await check().catch(() => undefined);
    if (value) return value;
    assert(Date.now() < until, `Timed out: ${what}`);
    await delay(500);
  }
}
async function tapText(text) {
  const until = Date.now() + 30_000;
  while (Date.now() < until) {
    await runAdb('shell', 'uiautomator', 'dump', '/sdcard/oc-ui.xml');
    const { stdout } = await runAdb('shell', 'cat', '/sdcard/oc-ui.xml');
    const node = [...stdout.matchAll(/<node [^>]*>/g)].map((m) => m[0]).find((n) => n.includes(`text="${text}"`));
    const bounds = node?.match(/bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/);
    if (bounds) {
      const [x1, y1, x2, y2] = bounds.slice(1).map(Number);
      await runAdb('shell', 'input', 'tap', String((x1 + x2) >> 1), String((y1 + y2) >> 1));
      return;
    }
    await delay(700);
  }
  assert.fail(`"${text}" never appeared on the phone`);
}

let phonePeer;
try {
  await waitFor('test service', () => rpc({ action: 'snapshot' }).then((r) => r.ok));
  const listing = await rpc({ action: 'bluetooth_devices' });
  assert.equal(listing.ok, true, listing.error);
  const list = JSON.parse(listing.result);
  console.log(`System-paired Bluetooth devices: ${list.devices.map((d) => d.name).join(', ') || 'none'}`);
  const phone = list.devices.find((d) => d.name.includes(phoneName));
  assert(phone, `${phoneName} isn't paired with this PC in Bluetooth settings`);
  const started = await rpc({ action: 'bluetooth_connect', address: phone.address });
  assert.equal(started.ok, true, started.error);
  console.log(`Dialing ${phone.name} over Bluetooth; this PC has no network path (loopback only).`);
  const request = await waitFor('pairing request over Bluetooth', async () => {
    const snap = (await rpc({ action: 'snapshot' })).snapshot;
    const failed = JSON.parse((await rpc({ action: 'bluetooth_devices' })).result).devices.find((d) => d.address === phone.address && d.state === 'failed');
    assert(!failed, `Bluetooth connection failed: ${failed?.error}`);
    return snap.pairingRequests[0];
  });
  phonePeer = request.peerId;
  console.log(`Pairing request from ${request.peerName}; code ${request.verificationCode}. Approving both sides.`);
  await tapText('Codes match');
  const approved = await rpc({ action: 'approve_pairing', requestId: request.id });
  assert.equal(approved.ok, true, approved.error);
  const peer = await waitFor('paired over Bluetooth', async () => (await rpc({ action: 'snapshot' })).snapshot.peers.find((p) => p.id === phonePeer && p.paired && p.online));
  assert.equal(peer.via, 'bluetooth');
  const sent = await rpc({ action: 'send_text', peerId: phonePeer, text: 'Hello over Bluetooth', kind: 'text' });
  assert.equal(sent.ok, true, sent.error);
  await waitFor('text delivered', async () => (await rpc({ action: 'snapshot' })).snapshot.messages.find((m) => m.text === 'Hello over Bluetooth' && ['delivered', 'opened'].includes(m.delivery)));
  console.log(`PASS: a new phone was paired and reached over Bluetooth alone (via=${peer.via}); text delivered.`);
} finally {
  if (phonePeer) {
    // Forget the test PC on this side; the phone drops it when told it was forgotten.
    await rpc({ action: 'unpair', peerId: phonePeer }).catch(() => undefined);
  }
  daemon.kill();
  await delay(500);
  await rm(fixture, { recursive: true, force: true }).catch(() => undefined);
}
