import { useEffect, useRef, useState } from 'react';
import { isComplete, isOutgoing, isShownTransfer } from './model';
import type { Snapshot } from './model';
import { t } from './i18n';

/**
 * Polite announcements for things that arrive while you are elsewhere:
 * received items, connections and pairing requests (WCAG 4.1.3). Only
 * changes after the first snapshot are announced, at most one per second.
 */
export function useAnnouncements(data: Snapshot | undefined) {
  const [message, setMessage] = useState('');
  const previous = useRef<Snapshot | undefined>(undefined);
  const last = useRef(0);
  const pending = useRef<string[]>([]);
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  useEffect(() => {
    const before = previous.current;
    previous.current = data;
    if (!before || !data) return;
    const name = (id: string) => data.peers.find((peer) => peer.id === id)?.name ?? t('device.fallbackName');
    const notes: string[] = [];
    const seen = new Set(before.messages.map((item) => item.id));
    for (const item of data.messages) if (!seen.has(item.id) && item.direction !== 'send') notes.push(t('announce.message', { device: name(item.peerId) }));
    for (const transfer of data.transfers.filter(isShownTransfer)) {
      const old = before.transfers.find((item) => item.id === transfer.id);
      if (isComplete(transfer) && !(old && isComplete(old))) notes.push(isOutgoing(transfer) ? t('announce.sent', { file: transfer.fileName, device: name(transfer.peerId) }) : t('announce.received', { file: transfer.fileName, device: name(transfer.peerId) }));
    }
    for (const peer of data.peers) {
      const old = before.peers.find((item) => item.id === peer.id);
      if (peer.paired && old?.paired && peer.online !== old.online) notes.push(peer.online ? t('announce.connected', { device: peer.name }) : t('announce.disconnected', { device: peer.name }));
    }
    for (const request of data.pairingRequests) if (!before.pairingRequests.some((item) => item.id === request.id)) notes.push(t('announce.pairing', { device: request.peerName }));
    if (!notes.length) return;
    pending.current.push(...notes);
    if (timer.current !== undefined) return;
    timer.current = window.setTimeout(() => {
      timer.current = undefined;
      last.current = Date.now();
      setMessage(pending.current.join(' '));
      pending.current = [];
    }, Math.max(0, 1000 - (Date.now() - last.current)));
  }, [data]);
  return message;
}
