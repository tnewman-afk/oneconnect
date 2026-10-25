export interface PeerPermissions { receiveFiles: boolean; receiveText: boolean; shareBattery?: boolean; syncClipboard?: boolean; shareLibrary?: boolean; shareMedia?: boolean }
export interface LocalBattery { level: number; charging: boolean }
export interface PeerBattery extends LocalBattery { updatedAt: number }
export interface Peer {
  id: string;
  name: string;
  platform: string;
  address: string;
  paired: boolean;
  online: boolean;
  lastSeen: number;
  permissions: PeerPermissions;
  battery?: PeerBattery | null;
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
}
export interface SharedItem { id: string; name: string; size: number; photo: boolean }
export interface RemoteLibrary { peerId: string; requestId: string; items: SharedItem[]; nextOffset?: number | null; loading: boolean; error?: string | null }
export interface MediaStatus { sessionId: string; title: string; artist: string; playing: boolean; positionMs: number; durationMs: number; actions: string[] }
export interface RemoteMedia { peerId: string; status: MediaStatus; updatedAt: number; error?: string | null }
export interface Snapshot {
  invitationMatch?: { invitationId: string; peerId: string; sessionId: string; active: boolean } | null;
  localDevice: { id: string; name: string; platform: string; port: number };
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
}
export interface PairingCode { id: string; modules: string[]; expiresInSeconds: number }
export interface ConnectReceipt { peerId: string; sessionId: string; pairingRequestId: string | null; paired: boolean }
export interface ServiceResponse { ok: boolean; snapshot?: Snapshot; result?: string | null; connection?: ConnectReceipt; error?: string }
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
  | { action: 'rename_local'; name: string };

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
export function friendlyError(error: unknown): string {
  if (typeof error === 'string') return error;
  if (error instanceof Error) return error.message;
  return 'That didn’t work. Please try again.';
}
