import { ArrowDownLeft, ArrowUpRight, Check, Clipboard, Copy, ExternalLink, FolderOpen, Link2, MessageSquare, X } from 'lucide-react';
import { isActive, isComplete, isLink, isOutgoing, progressOf, readableBytes } from './model';
import type { ActivityEntry, Message, Peer, Transfer } from './model';
import { t } from './i18n';
import { contextMenu } from './contextMenu';
import type { MenuEntry } from './contextMenu';

export interface ActivityHandlers {
  onCancel: (transfer: Transfer) => void;
  cancelPending: (transfer: Transfer) => boolean;
  onCopy: (message: Message) => void;
  onOpenLink: (message: Message) => void;
  onOpenFile: (transfer: Transfer, reveal: boolean) => void;
}

function dayLabel(at: number, now = new Date()): string {
  const date = new Date(at);
  const start = (value: Date) => new Date(value.getFullYear(), value.getMonth(), value.getDate()).getTime();
  const days = Math.round((start(now) - start(date)) / 86_400_000);
  if (days === 0) return t('time.today');
  if (days === 1) return t('time.yesterday');
  return date.toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: date.getFullYear() === now.getFullYear() ? undefined : 'numeric' });
}
function clock(at: number): string { return new Date(at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }); }
const known = (at: number) => at > 0 && at < 8.64e15;

export function transferLabel(transfer: Transfer, peerName: string): string {
  if (isComplete(transfer)) return isOutgoing(transfer) ? t('transfer.delivered') : t('transfer.saved');
  switch (transfer.status) {
    case 'hashing': return t('transfer.preparing');
    case 'queued': return t('transfer.waitingFor', { device: peerName });
    case 'waiting': return t('transfer.waitingAccept', { device: peerName });
    case 'sending': case 'receiving': return t('transfer.percent', { percent: Math.round(progressOf(transfer)) });
    case 'failed': return isOutgoing(transfer) ? t('transfer.failedSend') : t('transfer.failedReceive');
    case 'cancelled': return t('transfer.cancelled');
    default: return transfer.status.replaceAll('_', ' ');
  }
}

function TransferItem({ transfer, peerName, showPeer, handlers }: { transfer: Transfer; peerName: string; showPeer: boolean; handlers: ActivityHandlers }) {
  const percentage = progressOf(transfer);
  const active = isActive(transfer);
  const outgoing = isOutgoing(transfer);
  const saved = !outgoing && isComplete(transfer);
  const pending = handlers.cancelPending(transfer);
  return <>
    <span className={`activity-icon ${outgoing ? '' : 'incoming'}`} aria-hidden="true">{outgoing ? <ArrowUpRight size={18} /> : <ArrowDownLeft size={18} />}</span>
    <div className="activity-body"><strong className="activity-title" title={transfer.fileName}>{transfer.fileName}</strong>
      <span className="activity-meta">{showPeer && <>{outgoing ? t('activity.toDevice', { device: peerName }) : t('activity.fromDevice', { device: peerName })}<i>·</i></>}{readableBytes(transfer.totalBytes)}<i>·</i><span className={isComplete(transfer) ? 'success-text' : transfer.status === 'failed' ? 'danger-text' : ''}>{transferLabel(transfer, peerName)}</span></span>
      {active && <div className="transfer-progress" role="progressbar" aria-valuenow={Math.round(percentage)} aria-valuemin={0} aria-valuemax={100} aria-label={transfer.fileName}><span style={{ width: `${percentage}%` }} /></div>}
      {transfer.error && <p className="error-text inline">{transfer.error}</p>}
    </div>
    <div className="activity-actions">
      {active && <button className="button small secondary" aria-label={t('transfer.cancelNamed', { file: transfer.fileName })} aria-busy={pending || undefined} onClick={() => { if (!pending) handlers.onCancel(transfer); }}><X size={15} />{t('action.cancel')}</button>}
      {saved && <><button className="button small secondary" aria-label={t('activity.openNamed', { file: transfer.fileName })} onClick={() => handlers.onOpenFile(transfer, false)}><ExternalLink size={15} />{t('action.open')}</button><button className="button small secondary" aria-label={t('activity.showNamed', { file: transfer.fileName })} onClick={() => handlers.onOpenFile(transfer, true)}><FolderOpen size={15} />{t('action.showInFolder')}</button></>}
      {outgoing && isComplete(transfer) && <Check className="success-text" size={18} aria-hidden="true" />}
    </div>
  </>;
}

function deliveryLabel(message: Message, peerName: string): string {
  switch (message.delivery) {
    case 'opened': return t('delivery.opened');
    case 'delivered': return t('delivery.delivered');
    case 'queued': return t('delivery.queued', { device: peerName });
    case 'expired': return t('delivery.expired', { device: peerName });
    default: return t('delivery.sent');
  }
}
function MessageItem({ message, peerName, showPeer, handlers, updates = 1 }: { message: Message; peerName: string; showPeer: boolean; handlers: ActivityHandlers; updates?: number }) {
  const link = message.kind === 'link' || isLink(message.text);
  const sent = message.direction === 'send';
  const kind = message.kind === 'clipboard' || message.kind === 'clipboardSync' ? t('activity.kindClipboard') : link ? t('activity.kindLink') : t('activity.kindText');
  return <>
    <span className={`activity-icon ${sent ? '' : 'incoming'}`} aria-hidden="true">{link ? <Link2 size={18} /> : message.kind.startsWith('clipboard') ? <Clipboard size={18} /> : <MessageSquare size={18} />}</span>
    <div className="activity-body">
      <span className="activity-meta">{showPeer && <>{sent ? t('activity.toDevice', { device: peerName }) : t('activity.fromDevice', { device: peerName })}<i>·</i></>}{kind}{updates > 1 && <><i>·</i>{t('activity.clipboardUpdates', { count: updates })}</>}{sent && <><i>·</i>{deliveryLabel(message, peerName)}</>}</span>
      <p className={`activity-text ${link ? 'link' : ''}`}>{message.text}</p>
    </div>
    <div className="activity-actions">
      {link && <button className="button small secondary" aria-label={t('activity.openLinkNamed', { device: peerName })} onClick={() => handlers.onOpenLink(message)}><ExternalLink size={15} />{t('action.open')}</button>}
      <button className="button small secondary" aria-label={link ? t('activity.copyLink') : t('activity.copyText')} onClick={() => handlers.onCopy(message)}><Copy size={15} />{t('action.copy')}</button>
    </div>
  </>;
}

/** Right-click on an Activity line: the same actions as its buttons. */
function entryMenu(entry: ActivityEntry, handlers: ActivityHandlers): MenuEntry[] {
  if (entry.kind === 'transfer') {
    const transfer = entry.transfer;
    const saved = !isOutgoing(transfer) && isComplete(transfer);
    return [
      saved && { label: t('action.open'), action: () => handlers.onOpenFile(transfer, false) },
      saved && { label: t('action.showInFolder'), action: () => handlers.onOpenFile(transfer, true) },
      isActive(transfer) && { label: t('action.cancel'), action: () => handlers.onCancel(transfer), enabled: !handlers.cancelPending(transfer) },
    ];
  }
  const message = entry.message;
  const link = message.kind === 'link' || isLink(message.text);
  return [
    link && { label: t('action.open'), action: () => handlers.onOpenLink(message) },
    { label: t('action.copy'), action: () => handlers.onCopy(message) },
  ];
}

/** One timeline; consecutive clipboard syncs collapse into one line. */
export function ActivityList({ entries, peers, showPeer = false, chat = false, handlers, label }: { entries: ActivityEntry[]; peers: Peer[]; showPeer?: boolean; /** One device's own thread: what was sent sits on the right. */ chat?: boolean; handlers: ActivityHandlers; label: string }) {
  const name = (id: string) => peers.find((peer) => peer.id === id)?.name ?? t('device.fallbackName');
  const groups: Array<{ day: string; items: Array<{ entry: ActivityEntry; updates: number }> }> = [];
  const sync = (entry: ActivityEntry) => entry.kind === 'message' && entry.message.kind === 'clipboardSync';
  for (const entry of entries) {
    const day = known(entry.at) ? dayLabel(entry.at) : t('time.earlier');
    if (groups.at(-1)?.day !== day) groups.push({ day, items: [] });
    const items = groups.at(-1)!.items;
    const last = items.at(-1);
    if (last && sync(entry) && sync(last.entry) && last.entry.peerId === entry.peerId && last.entry.incoming === entry.incoming) items[items.length - 1] = { entry, updates: last.updates + 1 };
    else items.push({ entry, updates: 1 });
  }
  return <ol className={`activity-list ${chat ? 'chat' : ''}`} aria-label={label}>{groups.map((group) => <li key={group.day} className="activity-day"><h3>{group.day}</h3><ol>
    {group.items.map(({ entry, updates }) => <li key={`${entry.kind}:${entry.id}`} className={`activity-item ${entry.incoming ? 'incoming' : 'outgoing'}`} onContextMenu={contextMenu(() => entryMenu(entry, handlers))}>
      {entry.kind === 'transfer' ? <TransferItem transfer={entry.transfer} peerName={name(entry.peerId)} showPeer={showPeer} handlers={handlers} /> : <MessageItem message={entry.message} peerName={name(entry.peerId)} showPeer={showPeer} handlers={handlers} updates={updates} />}
      {known(entry.at) && <time className="activity-time" dateTime={new Date(entry.at).toISOString()}>{clock(entry.at)}</time>}
    </li>)}
  </ol></li>)}</ol>;
}
