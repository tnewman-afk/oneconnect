import { invoke, isTauri } from '@tauri-apps/api/core';
import type { Action, ServiceResponse } from './model';

export const nativeAvailable = isTauri();
export async function snapshot(): Promise<ServiceResponse> {
  if (!nativeAvailable) throw new Error('Open the desktop app to connect your devices.');
  return invoke<ServiceResponse>('service_snapshot');
}
export async function perform(action: Action): Promise<ServiceResponse> {
  if (!nativeAvailable) throw new Error('Open the desktop app to connect your devices.');
  return invoke<ServiceResponse>('service_action', { request: action });
}
export async function pickAndSend(peerId: string): Promise<ServiceResponse> {
  if (!nativeAvailable) throw new Error('File sharing is available in the desktop app.');
  return invoke<ServiceResponse>('pick_and_send', { peerId });
}
export async function readClipboard(): Promise<string> {
  if (!nativeAvailable) throw new Error('Clipboard access is available in the desktop app.');
  return invoke<string>('read_clipboard');
}
export async function writeClipboard(text: string): Promise<void> {
  if (!nativeAvailable) throw new Error('Clipboard access is available in the desktop app.');
  return invoke<void>('write_clipboard', { text });
}
