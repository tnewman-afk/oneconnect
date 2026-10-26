import { Channel, invoke, isTauri } from '@tauri-apps/api/core';
import type { Action, BatchEnvelope, ServiceResponse, PairingCode } from './model';
import type { ServiceFrame } from './store';

export const nativeAvailable = isTauri();
export async function createPairingCode(): Promise<PairingCode> {
  if (!nativeAvailable) throw new Error('Open the desktop app to show a pairing code.');
  return invoke<PairingCode>('create_pairing_code');
}
export async function revokePairingCode(invitationId: string): Promise<void> {
  if (!nativeAvailable) return;
  return invoke<void>('revoke_pairing_code', { invitationId });
}
export async function snapshot(): Promise<ServiceResponse> {
  if (!nativeAvailable) throw new Error('Open the desktop app to connect your devices.');
  return invoke<ServiceResponse>('service_snapshot');
}
/** Receive pushed state: one snapshot, then event batches, in order. */
export function subscribe(onFrame: (frame: ServiceFrame) => void): () => void {
  if (!nativeAvailable) return () => {};
  let active = true;
  const channel = new Channel<ServiceFrame>();
  channel.onmessage = (frame) => { if (active) onFrame(frame); };
  invoke<void>('subscribe_service', { channel }).catch(() => { if (active) onFrame({ type: 'unavailable', error: 'Couldn’t reach the connection service.' }); });
  return () => { active = false; };
}
export async function perform(action: Action): Promise<ServiceResponse> {
  if (!nativeAvailable) throw new Error('Open the desktop app to connect your devices.');
  return invoke<ServiceResponse>('service_action', { request: action });
}
export async function selectFiles(peerId: string): Promise<BatchEnvelope> {
  if (!nativeAvailable) throw new Error('File sharing is available in the desktop app.');
  return invoke<BatchEnvelope>('select_files', { peerId });
}
export async function batchSnapshot(): Promise<BatchEnvelope> {
  if (!nativeAvailable) throw new Error('File sharing is available in the desktop app.');
  return invoke<BatchEnvelope>('batch_snapshot');
}
export async function cancelBatch(batchId: string): Promise<BatchEnvelope> {
  if (!nativeAvailable) throw new Error('File sharing is available in the desktop app.');
  return invoke<BatchEnvelope>('cancel_batch', { batchId });
}
export async function readClipboard(): Promise<string> {
  if (!nativeAvailable) throw new Error('Clipboard access is available in the desktop app.');
  return invoke<string>('read_clipboard');
}
export async function writeClipboard(text: string): Promise<void> {
  if (!nativeAvailable) throw new Error('Clipboard access is available in the desktop app.');
  return invoke<void>('write_clipboard', { text });
}
export async function connectionAddresses(): Promise<string[]> {
  if (!nativeAvailable) throw new Error('Network addresses are available in the desktop app.');
  return invoke<string[]>('connection_addresses');
}

export async function publishLibraryFiles(photos: boolean): Promise<ServiceResponse> {
  if (!nativeAvailable) throw new Error('Open the desktop app to share a library.');
  return invoke<ServiceResponse>('publish_library_files', { photos });
}
export async function libraryPreview(itemId?: string, transferId?: string): Promise<string> {
  return invoke<string>('library_preview', { itemId: itemId ?? null, transferId: transferId ?? null });
}
