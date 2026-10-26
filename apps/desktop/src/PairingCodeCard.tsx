import { useMemo } from 'react';
import { Camera, LoaderCircle, RefreshCw } from 'lucide-react';
import type { PairingCode } from './model';

interface Props { code?: PairingCode; remaining: number; loading: boolean; error: string; onRenew: () => void }
export default function PairingCodeCard({ code, remaining, loading, error, onRenew }: Props) {
  const width = code?.modules.length ?? 0;
  const path = useMemo(() => code?.modules.flatMap((row, y) => Array.from(row, (bit, x) => bit === '1' ? `M${x + 4} ${y + 4}h1v1h-1z` : '')).join('') ?? '', [code]);
  return <section className="pair-code-card" aria-label="Scan with your phone">
    <div className="pair-code-intro"><Camera size={20} /><div><strong>Scan with your phone</strong><p>Open OneConnect on your phone, choose Add device › Scan code, and point it here. Works once. Refreshes automatically.</p></div></div>
    {loading ? <div className="pair-code-placeholder" role="status"><LoaderCircle className="spin" size={30} /><span>Creating your code…</span></div>
      : code && remaining > 0 ? <div className="pair-code-art"><svg viewBox={`0 0 ${width + 8} ${width + 8}`} role="img" aria-label="OneConnect pairing QR code" shapeRendering="crispEdges"><rect width={width + 8} height={width + 8} fill="#fff" /><path fill="#101416" d={path} /></svg></div>
        : <div className="pair-code-placeholder"><RefreshCw size={28} /><strong>{error ? 'Couldn’t show a code' : 'Getting a new code…'}</strong>{error && <p>{error}</p>}</div>}
    {error && <div className="pair-code-footer"><button className="text-button" disabled={loading} onClick={onRenew}><RefreshCw size={15} />Try again</button></div>}
  </section>;
}
