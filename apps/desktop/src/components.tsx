import { useEffect, useRef } from 'react';
import type { ReactNode } from 'react';
import { ArrowDownLeft, ArrowUpRight, Check, Laptop, Monitor, Smartphone, X } from 'lucide-react';
import type { Transfer } from './model';
import { isActive, isComplete, isOutgoing, progressOf, readableBytes } from './model';

export function Brand({ small = false }: { small?: boolean }) {
  return <span className={`brand ${small ? 'small' : ''}`}><span className="brand-mark" aria-hidden="true"><svg viewBox="0 0 48 48"><path d="M12 29c-7-7 4-21 12-14l7 7m5-3c7 7-4 21-12 14l-7-7" /><path className="link" d="m18 30 12-12" /></svg></span>{!small && <span>oneconnect<span className="brand-dot">.</span></span>}</span>;
}
export function PlatformIcon({ platform, size = 24 }: { platform: string; size?: number }) {
  return /android/i.test(platform) ? <Smartphone size={size} /> : /linux/i.test(platform) ? <Laptop size={size} /> : <Monitor size={size} />;
}
export function DeviceScene({ searching }: { searching: boolean }) {
  return <div className={`device-scene ${searching ? 'searching' : ''}`} aria-hidden="true">
    <div className="orbit orbit-one" /><div className="orbit orbit-two" /><div className="orbit orbit-three" />
    <div className="orbit-particle particle-one" /><div className="orbit-particle particle-two" />
    <div className="scene-laptop"><div className="laptop-screen"><div className="scene-wallpaper" /><Brand small /><span className="mini-line" /><span className="mini-line short" /></div><div className="laptop-base" /></div>
    <div className="scene-phone"><div className="phone-camera" /><div className="phone-wallpaper" /><Brand small /><div className="phone-dock"><span /><span /><span /></div></div>
    <div className="connection-spark"><Check size={14} /></div>
    <span className="scene-caption">YOUR DEVICES, TOGETHER</span>
  </div>;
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
export function TransferRow({ transfer, peerName, onCancel, busy }: { transfer: Transfer; peerName: string; onCancel: () => void; busy: boolean }) {
  const percentage = progressOf(transfer);
  const active = isActive(transfer);
  return <div className="transfer-row"><div className={`transfer-icon ${isOutgoing(transfer) ? '' : 'incoming'}`}>{isOutgoing(transfer) ? <ArrowUpRight size={21} /> : <ArrowDownLeft size={21} />}</div>
    <div className="transfer-content"><strong title={transfer.fileName}>{transfer.fileName}</strong><span>{peerName} <i>·</i> {readableBytes(transfer.totalBytes)} <i>·</i> <span className={isComplete(transfer) ? 'success-text' : ''}>{isComplete(transfer) ? 'Complete' : transfer.status.replaceAll('_', ' ')}</span></span>
      {active && <div className="transfer-progress" role="progressbar" aria-valuenow={Math.round(percentage)} aria-valuemin={0} aria-valuemax={100} aria-label={transfer.fileName}><span style={{ width: `${percentage}%` }} /></div>}{transfer.error && <p className="error-text">{transfer.error}</p>}</div>
    {active ? <button className="icon-button" aria-label={`Cancel ${transfer.fileName}`} onClick={onCancel} disabled={busy}><X size={17} /></button> : isComplete(transfer) ? <Check className="success-text" size={19} /> : null}
  </div>;
}
