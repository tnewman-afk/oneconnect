import { useMemo } from 'react';
import { Camera, LoaderCircle, RefreshCw, ShieldCheck } from 'lucide-react';
import type { PairingCode } from './model';

interface Props { code?: PairingCode; remaining: number; loading: boolean; error: string; onRenew: () => void }
export default function PairingCodeCard({ code, remaining, loading, error, onRenew }: Props) {
  const width = code?.modules.length ?? 0;
  const path = useMemo(() => code?.modules.flatMap((row, y) => Array.from(row, (bit, x) => bit === '1' ? `M${x + 4} ${y + 4}h1v1h-1z` : '')).join('') ?? '', [code]);
  return <section className="pair-code-card">
    <div className="pair-code-intro"><Camera size={20} /><div><strong>One scan. A little closer.</strong><p>Choose Scan a code in OneConnect on your phone.</p></div></div>
    {loading ? <div className="pair-code-placeholder" role="status"><LoaderCircle className="spin" size={30} /><span>Creating your code…</span></div>
      : code && remaining > 0 ? <div className="pair-code-art"><svg viewBox={`0 0 ${width + 8} ${width + 8}`} role="img" aria-label="OneConnect pairing QR code" shapeRendering="crispEdges"><rect width={width + 8} height={width + 8} fill="#fff" /><path fill="#101416" d={path} /></svg></div>
        : <div className="pair-code-placeholder"><RefreshCw size={28} /><strong>{error ? 'Your code needs another try.' : 'Time for a fresh code.'}</strong><p>{error || 'Codes last two minutes and work once.'}</p></div>}
    <div className="pair-code-footer"><span>{code && remaining > 0 ? `Expires in ${Math.floor(remaining / 60)}:${String(remaining % 60).padStart(2, '0')}` : 'Ready when you are'}</span><button className="text-button" disabled={loading} onClick={onRenew}><RefreshCw size={15} />New code</button></div>
    <p className="pair-code-note"><ShieldCheck size={16} />Then compare the code and approve on both screens.</p>
  </section>;
}
