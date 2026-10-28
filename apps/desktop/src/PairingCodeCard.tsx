import { useMemo } from 'react';
import { Camera, LoaderCircle, RefreshCw } from 'lucide-react';
import type { PairingCode } from './model';
import { t } from './i18n';

interface Props { code?: PairingCode; remaining: number; loading: boolean; error: string; onRenew: () => void }
export default function PairingCodeCard({ code, remaining, loading, error, onRenew }: Props) {
  const width = code?.modules.length ?? 0;
  const path = useMemo(() => code?.modules.flatMap((row, y) => Array.from(row, (bit, x) => bit === '1' ? `M${x + 4} ${y + 4}h1v1h-1z` : '')).join('') ?? '', [code]);
  return <section className="pair-code-card" aria-label={t('pairing.scanTitle')}>
    <div className="pair-code-intro"><Camera size={20} /><div><strong>{t('pairing.scanTitle')}</strong><p>{t('pairing.scanHelp')}</p></div></div>
    {loading ? <div className="pair-code-placeholder" role="status"><LoaderCircle className="spin" size={30} /><span>{t('pairing.creatingCode')}</span></div>
      : code && remaining > 0 ? <div className="pair-code-art"><svg viewBox={`0 0 ${width + 8} ${width + 8}`} role="img" aria-label={t('pairing.qrLabel')} shapeRendering="crispEdges"><rect width={width + 8} height={width + 8} fill="var(--qr-light)" /><path fill="var(--qr-dark)" d={path} /></svg></div>
        : <div className="pair-code-placeholder"><RefreshCw size={28} /><strong>{error ? t('pairing.codeFailed') : t('pairing.codeRenewing')}</strong>{error && <p>{error}</p>}</div>}
    {error && <div className="pair-code-footer"><button className="text-button" disabled={loading} onClick={onRenew}><RefreshCw size={15} />{t('action.tryAgain')}</button></div>}
  </section>;
}
