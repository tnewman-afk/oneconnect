/**
 * The real interface over made-up devices, to look at every state without
 * pairing anything. Served by the dev server at /preview.html and never part
 * of a build. `?state=empty`, `offline`, `requests` or `pairing` picks a scene.
 */
import type { Peer, Snapshot, Transfer } from '../model';

const now = Math.floor(Date.now() / 1000);
const scene = new URLSearchParams(location.search).get('state') ?? 'home';
const thumb = (a: string, b: string) => {
  const canvas = document.createElement('canvas'); canvas.width = canvas.height = 192;
  const context = canvas.getContext('2d')!;
  const gradient = context.createLinearGradient(0, 0, 192, 192); gradient.addColorStop(0, a); gradient.addColorStop(1, b);
  context.fillStyle = gradient; context.fillRect(0, 0, 192, 192);
  return canvas.toDataURL('image/jpeg', 0.7).split(',')[1];
};
const everything = ['files', 'text', 'battery', 'clipboard', 'media', 'library', 'status', 'notifications', 'photos', 'input', 'ring', 'lock', 'open'];
const can = Object.fromEntries(['files.folders', 'files.resume', 'ring', 'lock', 'open', 'status.share', 'notifications.share', 'notifications.calls', 'photos.share', 'input.share', 'input.remote', 'volume', 'folders'].map((f) => [f, 1]));
const online = scene !== 'offline';
const phone: Peer = { id: 'phone', name: 'Pixel 9 Pro', platform: 'android', deviceType: 'phone', address: '192.168.1.24:45454', paired: true, online, lastSeen: now - (online ? 0 : 7400), presence: online ? 'connected' : 'asleep', rttMs: 12, via: 'lan', permissions: { receiveFiles: true, receiveText: true, shareBattery: true, syncClipboard: true, shareMedia: true, ringDevice: true }, battery: online ? { level: 78, charging: true, updatedAt: now } : null, grantsFromPeer: everything, capabilities: can } as Peer;
const laptop: Peer = { ...phone, id: 'laptop', name: 'Travel laptop', platform: 'linux', deviceType: 'laptop', address: '192.168.1.31:45454', rttMs: 4, battery: { level: 34, charging: false, updatedAt: now }, grantsFromPeer: ['files', 'text', 'battery', 'ring', 'lock', 'awake'], capabilities: { 'files.folders': 1, ring: 1, lock: 1, awake: 1 } } as Peer;
const tablet: Peer = { ...phone, id: 'tablet', name: 'Galaxy Tab S9', deviceType: 'tablet', online: false, presence: 'offline', lastSeen: now - 86_400 * 2, battery: null, address: '192.168.1.40:45454' } as Peer;
const guest: Peer = { ...phone, id: 'guest', name: 'Sam’s Phone', paired: false, battery: null, grantsFromPeer: undefined, address: '192.168.1.77:45454' } as Peer;
const transfer = (id: string, fileName: string, size: number, direction: 'send' | 'receive', status = 'complete', done = size, at = now - 600): Transfer => ({ id, peerId: 'phone', fileName, totalBytes: size, transferredBytes: done, direction, status, startedAt: at }) as Transfer;
const channel = (peerId: string, name: string, key: string, body: unknown) => ({ id: `${peerId}/${name}/${key}`, peerId, channel: name, key, body, updatedAt: now });
const data: Snapshot = {
  localDevice: { id: 'pc', name: 'Studio PC', platform: 'windows', deviceType: 'desktop', port: 45454 },
  peers: scene === 'empty' ? [guest] : [phone, laptop, tablet, guest],
  pairingRequests: scene === 'requests' ? [{ id: 'r', peerId: 'guest', peerName: 'Sam’s Phone', verificationCode: '48213 90577', approvedLocally: false }] : [],
  fileOffers: scene === 'requests' ? [{ id: 'o', peerId: 'phone', fileName: 'Lake weekend.zip', size: 184_000_000, offeredAt: now }] : [],
  discoveryRunning: true, receiveDirectory: 'C:\\Users\\Alex\\Downloads\\OneConnect', localBattery: null, historyRetentionDays: 7,
  groups: scene === 'empty' ? [] : [{ id: 'g', name: 'My devices', members: ['phone', 'laptop', 'tablet'] }],
  transfers: scene === 'empty' ? [] : [
    transfer('t1', 'Lake weekend.mp4', 912_000_000, 'send', 'sending', 540_000_000, now - 40), transfer('t2', 'Boarding pass.pdf', 214_000, 'receive'),
    transfer('t3', 'IMG_20261221_184402.jpg', 4_812_000, 'receive', 'complete', 4_812_000, now - 90_000)],
  messages: scene === 'empty' ? [] : [
    { id: 'm1', peerId: 'phone', text: 'https://www.openstreetmap.org/directions', kind: 'link', receivedAt: now - 420, direction: 'receive' },
    { id: 'm2', peerId: 'phone', text: 'Gate changed to B14, boarding at 18:40', kind: 'text', receivedAt: now - 180, direction: 'send', delivery: 'delivered' },
    { id: 'm3', peerId: 'phone', text: '7HX2-99QP', kind: 'clipboard', receivedAt: now - 92_000, direction: 'send', delivery: 'opened' }],
  media: online ? [{ peerId: 'phone', updatedAt: now, status: { sessionId: 'player', title: 'Weightless', artist: 'Marconi Union', playing: true, positionMs: 94_000, durationMs: 480_000, actions: ['play', 'pause', 'next', 'previous', 'seek'] } }] : [],
  statuses: online ? [{ peerId: 'phone', updatedAt: now, status: { network: 'wifi', signal: 4, ringer: 'vibrate', storageFree: 82_000_000_000, storageTotal: 256_000_000_000 } }] : [],
  channels: online ? [
    channel('phone', 'volume', 'output', { level: 62, muted: false }), channel('phone', 'input', 'autoKeyboard', { ready: true }), channel('phone', 'input', 'remote', { ready: true }), channel('phone', 'folders', 'roots', { items: [{ id: 'p0', name: 'Camera' }, { id: 'p1', name: 'Documents' }] }),
    channel('phone', 'notifications', 'n1', { app: 'mail', appName: 'Mail', title: 'Priya Shah', text: 'The venue confirmed for the 14th. Can you check the final numbers?', time: now - 300, actions: [{ index: 0, title: 'Reply', reply: true }, { index: 1, title: 'Archive', reply: false }] }),
    channel('phone', 'notifications', 'n2', { app: 'cal', appName: 'Calendar', title: 'Flight to Lisbon', text: 'Tomorrow, 19:05', time: now - 5200, actions: [] }),
    ...[['#2fd6bd', '#1b7f93'], ['#f2c66d', '#b94138'], ['#8fd3e2', '#48670f'], ['#cef780', '#07705f'], ['#ffaba2', '#1b7f93']].map(([a, b], i) => channel('phone', 'photos', `recent:${i}`, { id: i, name: `IMG_${i}.jpg`, size: 3_200_000, taken: now - i * 600, thumb: thumb(a, b) }))] : [],
} as Snapshot;

let callbacks = 0;
const modules = Array.from({ length: 33 }, (_, y) => Array.from({ length: 33 }, (_, x) => {
  const eye = (cx: number, cy: number) => { const d = Math.max(Math.abs(x - cx), Math.abs(y - cy)); return d <= 4 ? (d === 3 || d <= 1 ? '1' : '0') : undefined; };
  return eye(3, 3) ?? eye(29, 3) ?? eye(3, 29) ?? ((x * 7 + y * 13 + x * y) % 5 < 2 ? '1' : '0');
}).join(''));
const answers: Record<string, (args: Record<string, unknown>) => unknown> = {
  subscribe_service: (args) => { const target = args.channel as { onmessage: (frame: unknown) => void }; setTimeout(() => target.onmessage({ type: 'snapshot', revision: 1, snapshot: data }), 30); },
  service_snapshot: () => ({ ok: true, snapshot: data, revision: 1 }),
  service_action: () => ({ ok: true }),
  batch_snapshot: () => ({ revision: 0, picking: false, batch: null }),
  host_settings: () => ({ autostart: true, notifications: true, globalShortcut: false }),
  set_host_settings: () => ({ autostart: true, notifications: true, globalShortcut: false }),
  connection_addresses: () => ['192.168.1.10', '100.84.12.7'],
  network_report: () => ({ networkProfile: 'private', firewallRule: true, tailscale: true }),
  create_pairing_code: () => ({ id: 'c'.repeat(32), modules, expiresInSeconds: 120 }),
  pc_settings: () => ({ commands: [{ name: 'Start backup', command: 'backup.cmd' }], folders: ['C:\\Users\\Alex\\Pictures'], share: null, bluetooth: true, dualLinks: true }),
  bluetooth_devices: () => ({ state: 'on', devices: [] }),
};
Object.assign(window, {
  isTauri: true,
  __TAURI_INTERNALS__: { metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } }, transformCallback: () => ++callbacks, unregisterCallback: () => {}, invoke: async (command: string, args: Record<string, unknown> = {}) => command.startsWith('plugin:') ? ++callbacks : answers[command]?.(args) ?? null },
  __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
});
await import('../main');
