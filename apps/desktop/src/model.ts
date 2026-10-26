export interface PeerPermissions { receiveFiles: boolean; receiveText: boolean; shareBattery?: boolean; syncClipboard?: boolean; shareLibrary?: boolean; shareMedia?: boolean }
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
}
export interface Message {
  id: string;
  peerId: string;
  text: string;
  kind: string;
  receivedAt: number;
  direction?: 'receive' | 'send';
  delivery?: 'sent' | 'delivered' | 'opened' | null;
}
export interface SharedItem { id: string; name: string; size: number; photo: boolean }
export interface RemoteLibrary { peerId: string; requestId: string; items: SharedItem[]; nextOffset?: number | null; loading: boolean; error?: string | null }
export interface MediaStatus { sessionId: string; title: string; artist: string; playing: boolean; positionMs: number; durationMs: number; actions: string[] }
export interface RemoteMedia { peerId: string; status: MediaStatus; updatedAt: number; error?: string | null }
export interface Snapshot {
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
  grantRequests?: GrantRequest[];
}
export interface PairingCode { id: string; modules: string[]; expiresInSeconds: number }
export interface ConnectReceipt { peerId: string; sessionId: string; pairingRequestId: string | null; paired: boolean }
export interface ServiceResponse { ok: boolean; snapshot?: Snapshot; revision?: number; result?: string | null; connection?: ConnectReceipt; error?: string }
export type BatchStatus = 'running' | 'waiting' | 'complete' | 'partial' | 'stopped' | 'cancelled' | 'interrupted';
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
export function batchActive(batch: FileBatch | null): boolean { return batch?.status === 'running' || batch?.status === 'waiting'; }
export type Action =
  | { action: 'connect'; address: string }
  | { action: 'approve_pairing' | 'reject_pairing'; requestId: string }
  | { action: 'unpair'; peerId: string }
  | { action: 'set_permission'; peerId: string; permission: 'files' | 'text' | 'battery' | 'clipboard' | 'library' | 'media'; value: 'allow' | 'block' }
  | { action: 'send_text'; peerId: string; text: string; kind: 'text' | 'clipboard' | 'clipboardSync' | 'link' }
  | { action: 'cancel_transfer'; transferId: string }
  | { action: 'browse_library'; peerId: string; offset: number }
  | { action: 'download_shared_file'; peerId: string; itemId: string }
  | { action: 'remove_shared_file'; itemId: string }
  | { action: 'media_command'; peerId: string; sessionId: string; command: string; positionMs: number }
  | { action: 'rename_local'; name: string }
  | { action: 'revision' }
  | { action: 'request_grant'; peerId: string; feature: 'files' | 'text' | 'battery' | 'clipboard' | 'library' | 'media' }
  | { action: 'dismiss_grant_request'; requestId: string }
  | { action: 'mark_opened'; messageId: string }
  | { action: 'test_connection'; peerId: string };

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
export function isActive(transfer: Transfer): boolean { return ['hashing', 'pending', 'queued', 'transferring', 'sending', 'receiving'].includes(transfer.status); }
export function isOutgoing(transfer: Transfer): boolean { return ['send', 'outgoing'].includes(transfer.direction); }
/** The engine's name rule: trimmed, 1–64 characters, no control characters. */
export const MAX_NAME_CHARACTERS = 64;
export function nameProblem(name: string): string {
  const trimmed = name.trim();
  const length = [...trimmed].length;
  // eslint-disable-next-line no-control-regex
  if (!length || length > MAX_NAME_CHARACTERS || /[\u0000-\u001f\u007f-\u009f]/.test(trimmed)) return `Use a name between 1 and ${MAX_NAME_CHARACTERS} characters.`;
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
  if (seconds < 60) return 'seen just now';
  if (seconds < 3600) return `seen ${Math.floor(seconds / 60)} min ago`;
  if (seconds < 86_400) return `seen ${Math.floor(seconds / 3600)} h ago`;
  const days = Math.floor(seconds / 86_400);
  return `seen ${days} ${days === 1 ? 'day' : 'days'} ago`;
}
export function deviceStatus(available: boolean, peer: Peer, now?: number): string {
  if (!peer.paired) return 'Nearby';
  if (available && peer.online) return peer.rttMs ? `Connected · ${peer.via === 'tailscale' ? 'Tailscale' : 'Wi‑Fi'} · ${peer.rttMs} ms` : 'Connected';
  const seen = seenAgo(peer.lastSeen, now);
  // A goodbye says why; otherwise all we know is when it was last seen.
  const label = available && peer.presence === 'paused' ? `Paused on ${peer.name}` : available && peer.presence === 'asleep' ? 'Asleep' : 'Offline';
  return seen ? `${label} · ${seen}` : label;
}
/** Messages that arrived from other devices, not ones sent from here. */
export function receivedMessages(messages: Message[]): Message[] { return messages.filter((message) => message.direction !== 'send'); }
export function friendlyError(error: unknown): string {
  if (typeof error === 'string') return error;
  if (error instanceof Error) return error.message;
  return 'That didn’t work. Please try again.';
}
