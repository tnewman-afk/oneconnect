import { useEffect, useState } from 'react';
import { Check, Download, ExternalLink, LoaderCircle, RotateCcw } from 'lucide-react';
import { progressOf } from './model';
import type { Peer, Snapshot, Transfer } from './model';
import * as service from './service';
import { t } from './i18n';

type Phase = 'idle' | 'starting' | 'receiving' | 'done' | 'failed';

/** The incoming transfer a download started: same device and name, begun after the click. */
export function downloadOf(data: Snapshot, peerId: string, fileName: string, since: number): Transfer | undefined {
  return data.transfers.filter((transfer) => transfer.peerId === peerId && transfer.direction === 'receive'
    && transfer.fileName === fileName && (transfer.startedAt ?? 0) >= since).at(-1);
}

/**
 * Download that becomes its own progress: the button fills with the
 * percentage as the file arrives, then turns into Open. `start` asks the
 * other device to send; it returns false when that failed.
 */
export default function DownloadButton({ peer, data, fileName, label, disabled, start, className = '', describedBy }: {
  peer: Peer; data: Snapshot; fileName: string; label: string; disabled?: boolean; start: () => Promise<boolean>; className?: string; describedBy?: string;
}) {
  const [since, setSince] = useState<number>();
  const transfer = since === undefined ? undefined : downloadOf(data, peer.id, fileName, since);
  const phase: Phase = since === undefined ? 'idle'
    : !transfer ? 'starting'
    : transfer.status === 'complete' ? 'done'
    : ['failed', 'cancelled'].includes(transfer.status) ? 'failed'
    : 'receiving';
  const percent = phase === 'done' ? 100 : transfer ? Math.round(progressOf(transfer)) : 0;
  // A request the other device never answers gives up after a while.
  useEffect(() => {
    if (phase !== 'starting') return;
    const timer = setTimeout(() => setSince(undefined), 30_000);
    return () => clearTimeout(timer);
  }, [phase]);
  async function click() {
    if (phase === 'done' && transfer) { void service.openReceived(transfer.id, false).catch(() => undefined); return; }
    if (phase === 'starting' || phase === 'receiving') return;
    // Transfer start times are whole seconds; allow for rounding.
    setSince(Math.floor(Date.now() / 1000) - 2);
    if (!(await start())) setSince(undefined);
  }
  const busy = phase === 'starting' || phase === 'receiving';
  const text = phase === 'starting' ? t('download.starting')
    : phase === 'receiving' ? t('transfer.percent', { percent })
    : phase === 'done' ? t('action.open')
    : phase === 'failed' ? t('action.tryAgain')
    : t('library.download');
  return <button type="button" className={`download-button ${phase} ${className}`} style={{ '--progress': `${percent}%` } as React.CSSProperties}
    disabled={disabled && phase !== 'done'} aria-busy={busy || undefined} aria-describedby={describedBy}
    aria-label={phase === 'idle' ? label : phase === 'done' ? t('activity.openNamed', { file: fileName }) : `${text}: ${fileName}`}
    onClick={() => void click()}>
    <span className="download-fill" aria-hidden="true" />
    <span className="download-content" key={phase}>
      {phase === 'starting' ? <LoaderCircle size={15} className="spin" /> : phase === 'done' ? <Check size={15} /> : phase === 'failed' ? <RotateCcw size={15} /> : phase === 'receiving' ? null : <Download size={15} />}
      <span>{text}</span>
      {phase === 'done' && <ExternalLink size={13} aria-hidden="true" />}
    </span>
    {busy && <span className="visually-hidden" role="status">{text}</span>}
  </button>;
}
