import { Check, FileUp, LoaderCircle, X } from 'lucide-react';
import { batchActive, readableBytes } from './model';
import type { FileBatch } from './model';

const labels: Record<FileBatch['status'], string> = { running: 'Sending your files', waiting: 'Waiting for a free transfer slot', complete: 'Every file delivered', partial: 'Finished with some files skipped', stopped: 'This batch has stopped', cancelled: 'Batch cancelled', interrupted: 'Some results need checking' };
const fileLabels: Record<string, string> = { waiting: 'Waiting', hashing: 'Preparing', queued: 'Starting', sending: 'Sending', complete: 'Delivered', failed: 'Failed', cancelled: 'Stopped', interrupted: 'Check receiving device' };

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
  return <section className={`panel batch-panel ${running ? 'batch-running' : ''}`} aria-label="File queue">
    <div className="batch-heading"><span className="batch-icon">{batch.status === 'complete' ? <Check size={24} /> : <FileUp size={24} />}</span><div><span className="eyebrow">{batch.items.length === 1 ? '1 file' : `${batch.items.length} files`}</span><h2>{labels[batch.status]}</h2><p>To {batch.peerName}</p></div>{running && <button className="button secondary small" disabled={cancelling} onClick={onCancel}>{cancelling ? <LoaderCircle size={14} className="spin" /> : <X size={14} />}{cancelling ? 'Cancelling…' : 'Cancel batch'}</button>}</div>
    <div className="batch-counts" role="status"><span><strong>{delivered}</strong> delivered</span>{failed > 0 && <span><strong>{failed}</strong> failed</span>}{stopped > 0 && <span><strong>{stopped}</strong> stopped</span>}{uncertain > 0 && <span className="batch-warning"><strong>{uncertain}</strong> to check</span>}{running && <span>{remaining} remaining</span>}</div>
    {running && <><div className="batch-progress" role="progressbar" aria-label="Batch bytes sent" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(progress)}><span style={{ width: `${progress}%` }} /></div><div className="batch-current"><span>{current?.fileName ?? (batch.status === 'waiting' ? 'Your files are ready when a slot opens.' : 'Getting the next file ready…')}</span><span>{readableBytes(moved)} / {readableBytes(total)}</span></div></>}
    {batch.error && <p className="batch-error">{batch.error}</p>}
    <details className="batch-details"><summary>See all {batch.items.length} files</summary><ol>{batch.items.map((file) => <li key={file.index}><div><strong title={file.fileName}>{file.fileName}</strong>{file.error && <p>{file.error}</p>}</div><span className={file.status === 'failed' || file.status === 'interrupted' ? 'batch-warning' : ''}>{fileLabels[file.status] ?? file.status}</span></li>)}</ol></details>
    {running && <p className="batch-note">Keep OneConnect open until these files are sent. A file already sending can finish after the window closes.</p>}
  </section>;
}
