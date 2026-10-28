import { Check, FileUp, LoaderCircle, X } from 'lucide-react';
import { batchActive, readableBytes } from './model';
import type { FileBatch } from './model';
import { t } from './i18n';
import type { PlainKey } from './i18n';

const labels: Record<FileBatch['status'], PlainKey> = { running: 'batch.running', waiting: 'batch.waiting', waiting_device: 'batch.waitingDevice', complete: 'batch.complete', partial: 'batch.partial', stopped: 'batch.stopped', cancelled: 'batch.cancelled', interrupted: 'batch.interrupted' };
const fileLabels: Record<string, PlainKey> = { waiting: 'batchFile.waiting', hashing: 'batchFile.hashing', queued: 'batchFile.queued', sending: 'batchFile.sending', complete: 'batchFile.complete', failed: 'batchFile.failed', cancelled: 'batchFile.cancelled', interrupted: 'batchFile.interrupted' };

export default function BatchPanel({ batch, cancelling, onCancel }: { batch: FileBatch; cancelling: boolean; onCancel: () => void }) {
  const running = batchActive(batch);
  const delivered = batch.items.filter((file) => file.status === 'complete').length;
  const failed = batch.items.filter((file) => file.status === 'failed').length;
  const stopped = batch.items.filter((file) => file.status === 'cancelled').length;
  const uncertain = batch.items.filter((file) => file.status === 'interrupted').length;
  const remaining = batch.items.filter((file) => ['waiting', 'hashing', 'queued', 'sending'].includes(file.status)).length;
  const current = batch.items.find((file) => ['hashing', 'queued', 'sending'].includes(file.status));
  const total = batch.items.reduce((sum, file) => sum + file.totalBytes, 0);
  const moved = batch.items.reduce((sum, file) => sum + Math.min(file.totalBytes, file.transferredBytes), 0);
  const progress = total > 0 ? Math.min(100, moved / total * 100) : 0;
  return <section className={`panel batch-panel ${running ? 'batch-running' : ''}`} aria-label={t('batch.label')}>
    <div className="batch-heading"><span className="batch-icon">{batch.status === 'complete' ? <Check size={24} /> : <FileUp size={24} />}</span><div><span className="eyebrow">{t('batch.files', { count: batch.items.length })}</span><h2>{t(labels[batch.status])}</h2><p>{t('activity.toDevice', { device: batch.peerName })}</p></div>{running && <button className="button secondary small" disabled={cancelling} onClick={onCancel}>{cancelling ? <LoaderCircle size={14} className="spin" /> : <X size={14} />}{cancelling ? t('batch.cancelling') : t('batch.cancel')}</button>}</div>
    <div className="batch-counts" role="status"><span>{t('batch.delivered', { count: delivered })}</span>{failed > 0 && <span>{t('batch.failed', { count: failed })}</span>}{stopped > 0 && <span>{t('batch.stoppedCount', { count: stopped })}</span>}{uncertain > 0 && <span className="batch-warning">{t('batch.toCheck', { count: uncertain })}</span>}{running && <span>{t('batch.remaining', { count: remaining })}</span>}</div>
    {running && <><div className="batch-progress" role="progressbar" aria-label={t('batch.progress')} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(progress)}><span style={{ width: `${progress}%` }} /></div><div className="batch-current"><span>{current?.fileName ?? (batch.status === 'waiting_device' ? t('transfer.waitingFor', { device: batch.peerName }) : batch.status === 'waiting' ? t('batch.slot') : t('batch.next'))}</span><span>{t('batch.bytes', { moved: readableBytes(moved), total: readableBytes(total) })}</span></div></>}
    {batch.error && <p className="batch-error">{batch.error}</p>}
    <details className="batch-details"><summary>{t('batch.seeAll', { count: batch.items.length })}</summary><ol>{batch.items.map((file) => <li key={file.index}><div><strong title={file.fileName}>{file.fileName}</strong>{file.error && <p>{file.error}</p>}</div><span className={file.status === 'failed' || file.status === 'interrupted' ? 'batch-warning' : ''}>{fileLabels[file.status] ? t(fileLabels[file.status]) : file.status}</span></li>)}</ol></details>
    {running && <p className="batch-note">{t('batch.note')}</p>}
  </section>;
}
