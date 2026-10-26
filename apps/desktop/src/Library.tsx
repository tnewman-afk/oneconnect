import { useEffect, useState } from 'react';
import { Download, File, Image, Plus, RefreshCw, Trash2 } from 'lucide-react';
import type { Peer, SharedItem, Snapshot } from './model';
import { readableBytes } from './model';
import * as service from './service';
import type { ServiceState } from './use-service';

type Service = Pick<ServiceState, 'run' | 'pending' | 'errorFor'>;

function LibraryItem({ item, local, peer, data, available, service: state }: { item: SharedItem; local: boolean; peer?: Peer; data?: Snapshot; available: boolean; service: Service }) {
  const [preview, setPreview] = useState<string>();
  const [previewError, setPreviewError] = useState('');
  const received = data?.transfers.slice().reverse().find((t) => t.peerId === peer?.id && t.fileName === item.name && t.direction === 'receive' && t.status === 'complete');
  const connected = available && (local || peer?.online === true);
  const downloadBlocked = !local && peer && !peer.permissions.receiveFiles;
  async function loadPreview() {
    try { setPreview(await service.libraryPreview(local ? item.id : undefined, local ? undefined : received?.id)); }
    catch (error) { setPreviewError(error instanceof Error ? error.message : String(error)); }
  }
  return <article className="library-item">
    {preview ? <img src={preview} alt={item.name} /> : item.photo ? <Image size={36} aria-hidden /> : <File size={28} aria-hidden />}
    <strong>{item.name}</strong><span>{readableBytes(item.size)}</span>
    <div className="library-item-actions">
      {local ? <button className="text-button" disabled={!connected} onClick={() => void state.run({ action: 'remove_shared_file', itemId: item.id })}><Trash2 size={15} />Stop sharing</button>
        : <button className="text-button" disabled={!connected || Boolean(downloadBlocked)} aria-describedby={downloadBlocked ? `blocked-${item.id}` : undefined} onClick={() => { if (peer) void state.run({ action: 'download_shared_file', peerId: peer.id, itemId: item.id }); }}><Download size={15} />Download</button>}
      {item.photo && (local || received) && !preview && <button className="text-button" disabled={!connected} onClick={() => void loadPreview()}>Preview</button>}
    </div>
    {downloadBlocked && <span id={`blocked-${item.id}`}>Turn on “{peer?.name} can send you files” to download.</span>}
    {previewError && <span role="status">{previewError}</span>}
  </article>;
}

export default function Library({ photos, data, available, service: state }: { photos: boolean; data?: Snapshot; available: boolean; service: Service }) {
  const [source, setSource] = useState('local');
  const peers = data?.peers.filter((p) => p.paired) ?? [];
  const peer = peers.find((p) => p.id === source);
  const local = source === 'local';
  const page = data?.libraries?.find((p) => p.peerId === source);
  const connected = available && peer?.online === true;
  const { run } = state;
  // Fetch on an explicit source change, including a reconnect. Polling supplies replies.
  useEffect(() => { if (!local && connected) void run({ action: 'browse_library', peerId: source, offset: 0 }); }, [local, connected, source, run]);
  const items = (local ? data?.sharedItems ?? [] : page?.items ?? []).filter((item) => !photos || item.photo);
  const libraryError = local ? state.errorFor('task') : state.errorFor(`library:${source}`);
  return <section className="panel library-panel">
    <div className="section-heading"><h2>{local ? (photos ? 'Photos you share' : 'Files you share') : `${peer?.name ?? 'Device'}’s ${photos ? 'photos' : 'shared files'}`}</h2><label className="source-field"><span>Show</span><select value={source} onChange={(event) => setSource(event.target.value)}>
      <option value="local">This PC</option>{peers.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
    </select></label></div>
    <p className="muted-text">{local ? 'Copies of the files you add are kept on this PC. Each device you allow can browse and download them.' : `Files ${peer?.name ?? 'this device'} has chosen to share. Download a photo to preview it.`}</p>
    <div className="library-toolbar">{local
      ? <button className="button primary" disabled={!available} aria-busy={state.pending('task') || undefined} onClick={() => { if (!state.pending('task')) void run(() => service.publishLibraryFiles(photos), 'task'); }}><Plus size={16} />{photos ? 'Add photos' : 'Add files'}</button>
      : <><button className="button secondary" disabled={!connected} onClick={() => void run({ action: 'browse_library', peerId: source, offset: 0 })}><RefreshCw size={16} />Refresh</button>
        {page?.nextOffset != null && <button className="button secondary" disabled={!connected} onClick={() => void run({ action: 'browse_library', peerId: source, offset: page.nextOffset! })}>More</button>}</>}
    </div>
    {!local && !connected && <p role="status">{peer?.name ?? 'This device'} is offline. Its shared files appear when it connects.</p>}
    {page?.loading && !local && <p role="status">Loading shared files…</p>}
    {(page?.error && !local) || libraryError ? <p role="alert" className="error-text">{(!local && page?.error) || libraryError}</p> : null}
    <div className={`library-grid ${photos ? 'photo-library' : ''}`}>{items.map((item) => <LibraryItem key={`${source}:${item.id}`} item={item} local={local} peer={peer} data={data} available={available} service={state} />)}</div>
    {!items.length && !page?.loading && <p className="small-muted">{photos ? 'No photos shared yet.' : 'No files shared yet.'}</p>}
  </section>;
}
