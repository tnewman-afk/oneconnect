import { t } from './i18n';
export interface PeerPermissions { receiveFiles: boolean; receiveText: boolean; shareBattery?: boolean; syncClipboard?: boolean; shareLibrary?: boolean; shareMedia?: boolean; askFiles?: boolean; ringDevice?: boolean; lockDevice?: boolean; keepAwake?: boolean; openLinks?: boolean; lockWhenAway?: boolean; shareStatus?: boolean; shareNotifications?: boolean; remoteInput?: boolean; runCommands?: boolean; sharePhotos?: boolean; pauseForCalls?: boolean; sendScreenshots?: boolean; alertLowBattery?: boolean; followFocus?: boolean; notesWhenActive?: boolean }
/** A ring or keep-awake in progress; `incoming` when another device is doing it here. */
export interface DeviceAction { id: string; peerId: string; kind: 'ring' | 'awake'; incoming: boolean; since: number; error?: string | null }
/** "Pixel 9 wants to send report.pdf", waiting for Accept or Decline. */
export interface FileOffer { id: string; peerId: string; fileName: string; size: number; offeredAt: number; files?: number | null; /** A device that isn't paired, offering as a guest. */ guestName?: string | null }
export interface LocalBattery { level: number; charging: boolean }
export interface PeerBattery extends LocalBattery { updatedAt: number }
export type DeviceType = 'phone' | 'tablet' | 'laptop' | 'desktop' | 'tv' | 'unknown';
export type Presence = 'connected' | 'connecting' | 'paused' | 'asleep' | 'offline';
export interface LocalDevice { id: string; name: string; platform: string; deviceType?: DeviceType; port: number }
export interface InvitationMatchState { invitationId: string; peerId: string; sessionId: string; active: boolean }
export interface GrantRequest { id: string; peerId: string; feature: string; requestedAt: number }
export interface Peer {
  id: string;
  name: string;
  platform: string;
  deviceType?: DeviceType;
  address: string;
  paired: boolean;
  online: boolean;
  lastSeen: number;
  permissions: PeerPermissions;
  battery?: PeerBattery | null;
  addresses?: string[];
  presence?: Presence;
  rttMs?: number | null;
  via?: string | null;
  /** What this device lets us do, as it last told us. */
  grantsFromPeer?: string[] | null;
  capabilities?: Record<string, number> | null;
}
export interface PairingRequest {
  id: string;
  peerId: string;
  peerName: string;
  verificationCode: string;
  approvedLocally: boolean;
  /** Made by scanning a code: one "Add …?" question replaces the comparison. */
  fromCode?: boolean;
  bluetoothAttempt?: string | null;
}
export interface Transfer {
  id: string;
  peerId: string;
  fileName: string;
  totalBytes: number;
  transferredBytes: number;
  direction: string;
  status: string;
  error?: string | null;
  /** Local start time in seconds; older engines omit it. */
  startedAt?: number;
  /** A sent folder's id: equal to `id` on the folder's own row, the folder's id on its files' rows. */
  folder?: string | null;
}
/** Devices that save a sent folder with its structure. */
export const takesFolders = (peer: Peer) => Boolean(peer.capabilities?.['files.folders']);
/** A folder's files show inside the folder's own entry, not one by one. */
export const isShownTransfer = (transfer: Transfer) => !transfer.folder || transfer.folder === transfer.id;
export interface Message {
  id: string;
  peerId: string;
  text: string;
  kind: string;
  receivedAt: number;
  direction?: 'receive' | 'send';
  delivery?: 'queued' | 'sent' | 'delivered' | 'opened' | 'expired' | null;
}
export interface SharedItem { id: string; name: string; size: number; photo: boolean }
export interface RemoteLibrary { peerId: string; requestId: string; items: SharedItem[]; nextOffset?: number | null; loading: boolean; error?: string | null }
export interface MediaStatus { sessionId: string; title: string; artist: string; playing: boolean; positionMs: number; durationMs: number; actions: string[] }
export interface RemoteMedia { peerId: string; status: MediaStatus; updatedAt: number; error?: string | null }
/** A phone's signal (0-4), network, storage in bytes and ringer; each absent when unknown. */
export interface PhoneStatus { signal?: number | null; network?: 'wifi' | 'cellular' | 'ethernet' | 'none' | null; storageFree?: number | null; storageTotal?: number | null; ringer?: 'normal' | 'vibrate' | 'silent' | null }
export interface RemoteStatus { peerId: string; status: PhoneStatus; updatedAt: number }
/** State another device shares over a channel (crates/core/src/channel.rs); id is "peer/channel/key". */
export interface ChannelState { id: string; peerId: string; channel: string; key: string; body: unknown; updatedAt: number }
/** One piece of shared channel state from a device, typed by the caller. */
export function channelState<T>(data: Snapshot, peerId: string, channel: string, key: string): T | undefined {
  return data.channels?.find((s) => s.peerId === peerId && s.channel === channel && s.key === key)?.body as T | undefined;
}
export interface Snapshot {
  /** While devices that aren't paired may send here: when it ends, in seconds. */
  guestUntil?: number | null;
  /** This PC's own groups; older services omit it. */
  groups?: DeviceGroup[];
  invitationMatch?: InvitationMatchState | null;
  localDevice: LocalDevice;
  peers: Peer[];
  pairingRequests: PairingRequest[];
  transfers: Transfer[];
  messages: Message[];
  discoveryRunning: boolean;
  receiveDirectory: string;
  localBattery?: LocalBattery | null;
  sharedItems?: SharedItem[];
  libraries?: RemoteLibrary[];
  media?: RemoteMedia[];
  statuses?: RemoteStatus[];
  channels?: ChannelState[];
  grantRequests?: GrantRequest[];
  /** Activity kept for 0 (until restart), 7 or 30 days. */
  historyRetentionDays?: number;
  fileOffers?: FileOffer[];
  actions?: DeviceAction[];
}
export interface PairingCode { id: string; modules: string[]; expiresInSeconds: number }
export interface ConnectReceipt { peerId: string; sessionId: string; pairingRequestId: string | null; paired: boolean }
/** One of this PC's own groups of paired devices. */
export interface DeviceGroup { id: string; name: string; members: string[] }
/** What a send to a group did for one device. */
export interface GroupSend { peerId: string; id?: string | null; error?: string | null }
export interface ServiceResponse { ok: boolean; snapshot?: Snapshot; revision?: number; result?: string | null; connection?: ConnectReceipt; error?: string }
export type BatchStatus = 'running' | 'waiting' | 'waiting_device' | 'complete' | 'partial' | 'stopped' | 'cancelled' | 'interrupted';
export interface QueuedFile {
  index: number;
  fileName: string;
  totalBytes: number;
  transferredBytes: number;
  status: string;
  transferId: string | null;
  error: string | null;
}
export interface FileBatch {
  id: string;
  peerId: string;
  peerName: string;
  status: BatchStatus;
  items: QueuedFile[];
  error: string | null;
}
export interface BatchEnvelope { revision: number; picking: boolean; batch: FileBatch | null }
export function batchActive(batch: FileBatch | null): boolean { return batch?.status === 'running' || batch?.status === 'waiting' || batch?.status === 'waiting_device'; }
export type Action =
  | { action: 'connect'; address: string }
  | { action: 'approve_pairing' | 'reject_pairing'; requestId: string }
  | { action: 'unpair'; peerId: string }
  | { action: 'set_permission'; peerId: string; permission: Feature | 'proximity' | 'calls' | 'screenshots' | 'batteryAlert' | 'followFocus' | 'notesWhenActive'; value: 'allow' | 'block' | 'ask' }
  | { action: 'request_action'; peerId: string; kind: ActionKind; active: boolean }
  | { action: 'stop_action'; peerId: string; kind: ActionKind }
  | { action: 'open_on_device'; peerId: string; url: string }
  | { action: 'channel_send'; peerId: string; channel: 'volume' | 'notifications' | 'commands' | 'folders' | 'photos' | 'input'; key: string; body: unknown }
  | { action: 'send_text'; peerId: string; text: string; kind: 'text' | 'clipboard' | 'clipboardSync' | 'link' }
  | { action: 'create_group'; name: string; members: string[] }
  | { action: 'open_guest_window' | 'close_guest_window' }
  | { action: 'bluetooth_devices' }
  | { action: 'bluetooth_connect'; address: string }
  | { action: 'rename_group'; groupId: string; name: string }
  | { action: 'set_group_members'; groupId: string; members: string[] }
  | { action: 'delete_group'; groupId: string }
  | { action: 'add_to_my_devices'; peerId: string }
  | { action: 'send_text_to_group'; groupId: string; text: string; kind: 'text' | 'link' }
  | { action: 'cancel_transfer'; transferId: string }
  | { action: 'browse_library'; peerId: string; offset: number }
  | { action: 'download_shared_file'; peerId: string; itemId: string }
  | { action: 'remove_shared_file'; itemId: string }
  | { action: 'media_command'; peerId: string; sessionId: string; command: string; positionMs: number }
  | { action: 'rename_local'; name: string }
  | { action: 'revision' }
  | { action: 'request_grant'; peerId: string; feature: Feature }
  | { action: 'dismiss_grant_request'; requestId: string }
  | { action: 'mark_opened'; messageId: string }
  | { action: 'test_connection'; peerId: string }
  | { action: 'set_history_retention'; days: 0 | 7 | 30 }
  | { action: 'clear_history' }
  | { action: 'answer_file_offer'; offerId: string; accept: boolean };

export const MAX_SHARED_TEXT_BYTES = 32_768;
export function shareableText(text: string): boolean {
  return text.trim().length > 0 && new TextEncoder().encode(text).byteLength <= MAX_SHARED_TEXT_BYTES;
}

export function canSend(available: boolean, peer?: Peer): boolean {
  return available && peer?.paired === true && peer.online;
}
export function currentBattery(available: boolean, peer: Peer, now = Date.now() / 1000): PeerBattery | null {
  const battery = peer.battery;
  if (!canSend(available, peer) || !battery || !Number.isInteger(battery.level) || battery.level < 0 || battery.level > 100 || typeof battery.charging !== 'boolean' || !Number.isInteger(battery.updatedAt) || battery.updatedAt < 0 || battery.updatedAt > now || now - battery.updatedAt > 120) return null;
  return battery;
}
export function canApprovePairing(available: boolean, request: PairingRequest | undefined, compared: boolean): boolean {
  return available && Boolean(request && !request.approvedLocally) && compared;
}
export function readableBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  const exponent = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), 4);
  return `${(bytes / 1024 ** exponent).toFixed(exponent > 0 ? 1 : 0)} ${units[exponent]}`;
}
export function progressOf(transfer: Transfer): number {
  if (isComplete(transfer)) return 100;
  if (!transfer.totalBytes) return 0;
  return Math.min(100, Math.max(0, transfer.transferredBytes / transfer.totalBytes * 100));
}
export function isComplete(transfer: Transfer): boolean { return ['complete', 'completed'].includes(transfer.status); }
export function isActive(transfer: Transfer): boolean { return ['hashing', 'pending', 'queued', 'waiting', 'transferring', 'sending', 'receiving'].includes(transfer.status); }
/** Text and links can wait for an offline device; files need it connected. */
export function canQueue(available: boolean, peer?: Peer): boolean { return available && peer?.paired === true; }
export function isOutgoing(transfer: Transfer): boolean { return ['send', 'outgoing'].includes(transfer.direction); }
/** The engine's name rule: trimmed, 1–64 characters, no control characters. */
export const MAX_NAME_CHARACTERS = 64;
export function nameProblem(name: string): string {
  const trimmed = name.trim();
  const length = [...trimmed].length;
  // eslint-disable-next-line no-control-regex
  if (!length || length > MAX_NAME_CHARACTERS || /[\u0000-\u001f\u007f-\u009f]/.test(trimmed)) return t('settings.nameRule', { max: MAX_NAME_CHARACTERS });
  return '';
}
/** A message that is only a web address is sent as a link. */
export function isLink(text: string): boolean {
  const value = text.trim();
  if (!value || /\s/.test(value)) return false;
  try { const url = new URL(value); return url.protocol === 'https:' || url.protocol === 'http:'; } catch { return false; }
}
/** "Offline · seen 2 h ago" style ages from a Unix time in seconds. */
export function seenAgo(lastSeen: number, now = Date.now() / 1000): string {
  if (!Number.isFinite(lastSeen) || lastSeen <= 0) return '';
  const seconds = Math.max(0, now - lastSeen);
  if (seconds < 60) return t('status.seenNow');
  if (seconds < 3600) return t('status.seenMinutes', { count: Math.floor(seconds / 60) });
  if (seconds < 86_400) return t('status.seenHours', { count: Math.floor(seconds / 3600) });
  return t('status.seenDays', { count: Math.floor(seconds / 86_400) });
}
export function deviceStatus(available: boolean, peer: Peer, now?: number): string {
  if (!peer.paired) return t('nearby.title');
  if (available && peer.online) {
    if (!peer.rttMs) return t('status.connected');
    if (peer.via === 'bluetooth') return t('status.connectedBluetooth', { ms: peer.rttMs });
    return peer.via === 'tailscale' ? t('status.connectedTailscale', { ms: peer.rttMs }) : t('status.connectedWifi', { ms: peer.rttMs });
  }
  const seen = seenAgo(peer.lastSeen, now);
  // A goodbye says why; otherwise all we know is when it was last seen.
  const label = available && peer.presence === 'paused' ? t('status.pausedOn', { device: peer.name }) : available && peer.presence === 'asleep' ? t('status.asleep') : t('status.offline');
  return seen ? t('status.withSeen', { status: label, seen }) : label;
}
/** Messages that arrived from other devices, not ones sent from here. */
export function receivedMessages(messages: Message[]): Message[] { return messages.filter((message) => message.direction !== 'send'); }
export function friendlyError(error: unknown): string {
  if (typeof error === 'string') return error;
  if (error instanceof Error) return error.message;
  return t('error.generic');
}
/** Engines report seconds; a few older paths used milliseconds. */
export function toMillis(time: number | undefined): number {
  if (!time || !Number.isFinite(time)) return 0;
  return time > 1e12 ? time : time * 1000;
}
export type ActivityEntry =
  | { kind: 'transfer'; id: string; peerId: string; at: number; incoming: boolean; transfer: Transfer }
  | { kind: 'message'; id: string; peerId: string; at: number; incoming: boolean; message: Message };
/**
 * Files, text, links and clipboard in one timeline, oldest first. Transfers
 * from engines without a start time keep their arrival order at the end.
 */
export function activityOf(snapshot: Snapshot | undefined, peerId?: string): ActivityEntry[] {
  if (!snapshot) return [];
  const entries: ActivityEntry[] = [
    ...snapshot.transfers.filter(isShownTransfer).map((transfer, index) => ({ kind: 'transfer' as const, id: transfer.id, peerId: transfer.peerId, at: toMillis(transfer.startedAt) || Number.MAX_SAFE_INTEGER - snapshot.transfers.length + index, incoming: !isOutgoing(transfer), transfer })),
    ...snapshot.messages.map((message) => ({ kind: 'message' as const, id: message.id, peerId: message.peerId, at: toMillis(message.receivedAt), incoming: message.direction !== 'send', message })),
  ];
  return entries.filter((entry) => !peerId || entry.peerId === peerId).sort((a, b) => a.at - b.at);
}
/** Features a peer can use with us, and what we can use on it, by grant id. */
export const FEATURES = ['files', 'text', 'battery', 'clipboard', 'library', 'media', 'ring', 'lock', 'awake', 'open', 'status', 'notifications', 'input', 'commands', 'photos'] as const;
export type Feature = typeof FEATURES[number];
/** Ring, Lock and Keep awake: things one device asks another to do. */
export const ACTIONS = ['ring', 'lock', 'awake', 'open'] as const;
export type ActionKind = typeof ACTIONS[number];
export const PERMISSION_FIELD: Record<Feature, keyof PeerPermissions> = { files: 'receiveFiles', text: 'receiveText', battery: 'shareBattery', clipboard: 'syncClipboard', library: 'shareLibrary', media: 'shareMedia', ring: 'ringDevice', lock: 'lockDevice', awake: 'keepAwake', open: 'openLinks', status: 'shareStatus', notifications: 'shareNotifications', input: 'remoteInput', commands: 'runCommands', photos: 'sharePhotos' };
const SHARED_BY_OWNER: readonly Feature[] = ['status', 'notifications', 'photos', 'input', 'commands'];
/** Whether the peer's OneConnect can do this at all (older builds and phones can't lock). */
export function peerSupports(peer: Peer, feature: Feature): boolean {
  // Only the device that has it can offer it: a phone its status, notifications and photos, a PC its input and quick actions.
  if (SHARED_BY_OWNER.includes(feature)) return Boolean(peer.capabilities?.[`${feature}.share`]);
  return !(ACTIONS as readonly string[]).includes(feature) || Boolean(peer.capabilities?.[feature]);
}
/** What the peer last told us it allows; undefined when an older peer hasn't said. */
export function peerAllows(peer: Peer, feature: Feature): boolean | undefined {
  if (!peer.grantsFromPeer) return undefined;
  return peer.grantsFromPeer.includes(feature);
}
/** Recommended grants when adding a device, by whose it is (plan §12.1). */
export function trustDefaults(mine: boolean): Record<Feature, boolean> {
  return mine
    ? { files: true, text: true, battery: true, clipboard: true, media: true, library: false, ring: true, lock: false, awake: false, open: false, status: false, notifications: false, input: false, commands: false, photos: false }
    : { files: true, text: true, battery: false, clipboard: false, media: false, library: false, ring: false, lock: false, awake: false, open: false, status: false, notifications: false, input: false, commands: false, photos: false };
}
