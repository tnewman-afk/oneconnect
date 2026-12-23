import { useEffect, useRef } from 'react';
import type { ReactNode } from 'react';
import { Check, Laptop, Monitor, Smartphone, Tablet, Tv, X } from 'lucide-react';
import type { DeviceType, Peer } from './model';
import { t } from './i18n';

export function Brand({ small = false }: { small?: boolean }) {
  return <span className={`brand ${small ? 'small' : ''}`}><span className="brand-mark" aria-hidden="true"><svg viewBox="0 0 48 48"><path d="M12 29c-7-7 4-21 12-14l7 7m5-3c7 7-4 21-12 14l-7-7" /><path className="link" d="m18 30 12-12" /></svg></span>{!small && <span>{t('app.name')}</span>}</span>;
}
/** The same line drawings as the Android app; lit while the device is connected. Decorative. */
export function DeviceArt({ type, platform = '', online, size = 56 }: { type?: DeviceType; platform?: string; online: boolean; size?: number }) {
  const kind = type && type !== 'unknown' ? type : /android/i.test(platform) ? 'phone' : 'desktop';
  return <svg className={`device-art ${online ? 'online' : ''}`} width={size} height={size} viewBox="0 0 48 48" aria-hidden="true">
    {kind === 'phone' && <><rect className="glass" x="14.5" y="5" width="19" height="38" rx="4" /><path d="M21.5 38.5h5" /></>}
    {kind === 'tablet' && <rect className="glass" x="6" y="10.5" width="36" height="27" rx="3" />}
    {kind === 'laptop' && <><rect className="glass" x="9.5" y="10.5" width="29" height="20" rx="2.2" /><path d="M5 36h38" /></>}
    {kind === 'tv' && <><rect className="glass" x="4" y="9.5" width="40" height="24" rx="2" /><path d="M12.5 39h5M30.5 39h5" /></>}
    {kind === 'desktop' && <><rect className="glass" x="6" y="7.5" width="36" height="24" rx="2.4" /><path d="M24 31.5v7M16.5 39h15" /></>}
  </svg>;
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
  const os = /android/i.test(platform) ? t('platform.android') : /windows/i.test(platform) ? t('platform.windows') : /linux/i.test(platform) ? t('platform.linux') : '';
  const kinds: Record<DeviceType, string> = { phone: t('deviceType.phone'), tablet: t('deviceType.tablet'), laptop: t('deviceType.laptop'), desktop: t('deviceType.desktop'), tv: t('deviceType.tv'), unknown: '' };
  const kind = kinds[type ?? 'unknown'];
  if (os && kind) return t('deviceType.withPlatform', { platform: os, type: kind });
  return os || kind || t('deviceType.unknown');
}
/** Connected / Connecting / Paused / Asleep / Offline, with shape, text and colour. */
export function presenceOf(available: boolean, peer: Peer): 'connected' | 'paused' | 'asleep' | 'offline' {
  if (available && peer.online) return 'connected';
  if (available && peer.presence === 'paused') return 'paused';
  if (available && peer.presence === 'asleep') return 'asleep';
  return 'offline';
}
export function StatusDot({ presence }: { presence: ReturnType<typeof presenceOf> }) {
  return <span className={`status-dot ${presence}`} aria-hidden="true" />;
}
export function EmptyState({ icon, title, description, children }: { icon: ReactNode; title: string; description: string; children?: ReactNode }) {
  return <div className="empty-state"><span className="empty-icon">{icon}</span><h3>{title}</h3><p>{description}</p>{children}</div>;
}
export function Modal({ title, subtitle, onClose, children, wide = false, className = '' }: { title: string; subtitle?: string; onClose: () => void; children: ReactNode; wide?: boolean; className?: string }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { const current = dialog.current; current?.showModal(); return () => current?.close(); }, []);
  return <dialog ref={dialog} className={`modal ${wide ? 'wide' : ''} ${className}`} aria-label={title} onCancel={(event) => { event.preventDefault(); onClose(); }} onClick={(event) => { if (event.target === event.currentTarget) onClose(); }}>
    <div className="modal-content"><button className="icon-button modal-close" onClick={onClose} aria-label={t('action.close')}><X size={20} /></button><h2>{title}</h2>{subtitle && <p className="modal-subtitle">{subtitle}</p>}{children}</div>
  </dialog>;
}
/**
 * A pending switch keeps its focus and stays operable for assistive
 * technology; it only ignores repeat activation until the change is saved.
 */
export function PermissionSwitch({ label, description, allowed, disabled, pending = false, error = '', onChange, tag }: { label: string; description?: string; allowed: boolean; disabled: boolean; pending?: boolean; error?: string; onChange: () => void; tag?: string }) {
  return <div className="sharing-control"><div><strong>{label}{tag && <span className="tag">{tag}</span>}</strong>{description && <p>{description}</p>}{error && <p className="error-text inline" role="alert">{error}</p>}</div><button className="sharing-switch" type="button" role="switch" aria-label={label} aria-checked={allowed} aria-busy={pending || undefined} disabled={disabled} onClick={() => { if (!pending) onChange(); }}><span className="switch-thumb"><Check size={12} /></span></button></div>;
}
/** An action that stays visible when unavailable, and says why. */
export function QuickAction({ icon, label, onClick, disabled = false, reason = '', pending = false, primary = false }: { icon: ReactNode; label: string; onClick: () => void; disabled?: boolean; reason?: string; pending?: boolean; primary?: boolean }) {
  return <button className={`quick-action ${primary ? 'primary' : ''}`} disabled={disabled} title={disabled ? reason : undefined} aria-description={disabled && reason ? reason : undefined} aria-busy={pending || undefined} onClick={() => { if (!pending) onClick(); }}>{icon}<span>{label}</span></button>;
}
/** A few numbers worth seeing first, in one card. */
export function Stats({ items, label }: { items: Array<{ label: string; value: string; detail?: string } | null | undefined | false>; label: string }) {
  const shown = items.filter((item): item is { label: string; value: string; detail?: string } => Boolean(item));
  if (shown.length < 2) return null;
  return <dl className="stats" aria-label={label}>{shown.map((item) => <div key={item.label}><dt>{item.label}</dt><dd><strong>{item.value}</strong>{item.detail && <span>{item.detail}</span>}</dd></div>)}</dl>;
}
