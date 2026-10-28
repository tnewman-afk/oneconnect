import { ClipboardList, Copy, Image } from 'lucide-react';
import type { Snapshot } from './model';
import { t } from './i18n';

const KEEP = 20;

/** Clips shared between this PC and its devices, newest first: copy any again, open an image. */
export default function ClipboardHistory({ data, onCopy, onOpenReceived }: { data?: Snapshot; onCopy: (text: string) => void; onOpenReceived: (transferId: string) => void }) {
  if (!data) return null;
  const name = (peerId: string) => data.peers.find((p) => p.id === peerId)?.name ?? '';
  const texts = data.messages.filter((m) => m.kind === 'clipboard' || m.kind === 'clipboardSync')
    .map((m) => ({ id: m.id, at: m.receivedAt, peerId: m.peerId, text: m.text as string | undefined, transferId: undefined as string | undefined }));
  // Copied images arrive as files named by the sending clipboard.
  const images = data.transfers.filter((tr) => tr.direction === 'receive' && tr.status === 'complete' && /^clipboard-\d+\.png$/.test(tr.fileName))
    .map((tr) => ({ id: tr.id, at: tr.startedAt ?? 0, peerId: tr.peerId, text: undefined, transferId: tr.id }));
  const items = [...texts, ...images].sort((a, b) => b.at - a.at).slice(0, KEEP);
  return <details className="clipboard-history">
    <summary><ClipboardList size={16} aria-hidden="true" />{t('clipboard.history')}</summary>
    {items.length === 0 ? <p className="small-muted">{t('clipboard.historyEmpty')}</p> : <ul>{items.map((item) => <li key={item.id}>
      {item.text != null ? <span className="clip-text">{item.text}</span> : <span className="clip-text"><Image size={14} aria-hidden="true" /> {t('clipboard.image', { device: name(item.peerId) })}</span>}
      <span className="small-muted">{name(item.peerId)}</span>
      {item.text != null
        ? <button className="icon-button" aria-label={`${t('clipboard.copyAgain')}: ${item.text.slice(0, 40)}`} onClick={() => onCopy(item.text ?? '')}><Copy size={15} /></button>
        : <button className="icon-button" aria-label={`${t('action.open')}: ${t('clipboard.image', { device: name(item.peerId) })}`} onClick={() => item.transferId && onOpenReceived(item.transferId)}><Image size={15} /></button>}
    </li>)}</ul>}
  </details>;
}
