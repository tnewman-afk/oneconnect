import { useEffect, useRef } from 'react';
import type { ReactNode } from 'react';
import { ArrowDownLeft, ArrowUpRight, Check, Laptop, Monitor, Smartphone, Tablet, Tv, X } from 'lucide-react';
import type { DeviceType, Transfer } from './model';
import { isActive, isComplete, isOutgoing, progressOf, readableBytes } from './model';

export function Brand({ small = false }: { small?: boolean }) {
  return <span className={`brand ${small ? 'small' : ''}`}><span className="brand-mark" aria-hidden="true"><svg viewBox="0 0 48 48"><path d="M12 29c-7-7 4-21 12-14l7 7m5-3c7 7-4 21-12 14l-7-7" /><path className="link" d="m18 30 12-12" /></svg></span>{!small && <span>oneconnect<span className="brand-dot">.</span></span>}</span>;
}
/** Devices report their own type. Older peers fall back to their platform. */
export function DeviceIcon({ type, platform = '', size = 24 }: { type?: DeviceType; platform?: string; size?: number }) {
  const kind = type && type !== 'unknown' ? type : /android/i.test(platform) ? 'phone' : 'desktop';
  if (kind === 'phone') return <Smartphone size={size} />;
  if (kind === 'tablet') return <Tablet size={size} />;
  if (kind === 'laptop') return <Laptop size={size} />;
  if (kind === 'tv') return <Tv size={size} />;
  return <Monitor size={size} />;
}
export function deviceTypeLabel(type?: DeviceType, platform = ''): string {
  const os = /android/i.test(platform) ? 'Android' : /windows/i.test(platform) ? 'Windows' : /linux/i.test(platform) ? 'Linux' : '';
  const kind = { phone: 'phone', tablet: 'tablet', laptop: 'laptop', desktop: 'PC', tv: 'TV', unknown: '' }[type ?? 'unknown'];
  return [os, kind].filter(Boolean).join(' ') || 'Device';
}
export function EmptyState({ icon, title, description, children }: { icon: ReactNode; title: string; description: string; children?: ReactNode }) {
  return <div className="empty-state"><span className="empty-icon">{icon}</span><h3>{title}</h3><p>{description}</p>{children}</div>;
}
export function Modal({ title, subtitle, onClose, children, wide = false }: { title: string; subtitle?: string; onClose: () => void; children: ReactNode; wide?: boolean }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { const current = dialog.current; current?.showModal(); return () => current?.close(); }, []);
  return <dialog ref={dialog} className={`modal ${wide ? 'wide' : ''}`} aria-label={title} onCancel={onClose} onClick={(event) => { if (event.target === event.currentTarget) onClose(); }}>
    <div className="modal-content"><button className="icon-button modal-close" onClick={onClose} aria-label="Close"><X size={20} /></button><h2>{title}</h2>{subtitle && <p className="modal-subtitle">{subtitle}</p>}{children}</div>
  </dialog>;
}
/**
 * A pending switch keeps its focus and stays operable for assistive
 * technology; it only ignores repeat activation until the change is saved.
 */
export function PermissionSwitch({ label, description, allowed, disabled, pending = false, error = '', onChange }: { label: string; description?: string; allowed: boolean; disabled: boolean; pending?: boolean; error?: string; onChange: () => void }) {
  return <div className="sharing-control"><div><strong>{label}</strong>{description && <p>{description}</p>}{error && <p className="error-text inline" role="alert">{error}</p>}</div><button className="sharing-switch" type="button" role="switch" aria-label={label} aria-checked={allowed} aria-busy={pending || undefined} disabled={disabled} onClick={() => { if (!pending) onChange(); }}><span className="switch-thumb"><Check size={12} /></span></button></div>;
}
export function TransferRow({ transfer, peerName, onCancel, pending = false }: { transfer: Transfer; peerName: string; onCancel: () => void; pending?: boolean }) {
  const percentage = progressOf(transfer);
  const active = isActive(transfer);
  return <div className="transfer-row"><div className={`transfer-icon ${isOutgoing(transfer) ? '' : 'incoming'}`}>{isOutgoing(transfer) ? <ArrowUpRight size={21} /> : <ArrowDownLeft size={21} />}</div>
    <div className="transfer-content"><strong title={transfer.fileName}>{transfer.fileName}</strong><span>{isOutgoing(transfer) ? `To ${peerName}` : `From ${peerName}`} <i>·</i> {readableBytes(transfer.totalBytes)} <i>·</i> <span className={isComplete(transfer) ? 'success-text' : ''}>{transferLabel(transfer)}</span></span>
      {active && <div className="transfer-progress" role="progressbar" aria-valuenow={Math.round(percentage)} aria-valuemin={0} aria-valuemax={100} aria-label={transfer.fileName}><span style={{ width: `${percentage}%` }} /></div>}{transfer.error && <p className="error-text">{transfer.error}</p>}</div>
    {active ? <button className="icon-button" aria-label={`Cancel ${transfer.fileName}`} aria-busy={pending || undefined} onClick={() => { if (!pending) onCancel(); }}><X size={17} /></button> : isComplete(transfer) ? <Check className="success-text" size={19} /> : null}
  </div>;
}
function transferLabel(transfer: Transfer): string {
  if (isComplete(transfer)) return isOutgoing(transfer) ? 'Delivered' : 'Saved';
  switch (transfer.status) {
    case 'hashing': return 'Preparing';
    case 'queued': return 'Waiting for the other device';
    case 'sending': case 'receiving': return `${Math.round(progressOf(transfer))}%`;
    case 'failed': return isOutgoing(transfer) ? 'Couldn’t send' : 'Couldn’t receive';
    case 'cancelled': return 'Cancelled';
    default: return transfer.status.replaceAll('_', ' ');
  }
}
