import { useEffect, useState } from 'react';
import { Download, File, Image, Plus, RefreshCw, Trash2 } from 'lucide-react';
import type { Action, Peer, ServiceResponse, SharedItem, Snapshot } from './model';
import { readableBytes } from './model';
import * as service from './service';

type Run = (action: Action | (() => Promise<ServiceResponse>)) => Promise<ServiceResponse | undefined>;

function LibraryItem({ item, local, peer, data, disabled, run }: { item: SharedItem; local: boolean; peer?: Peer; data?: Snapshot; disabled: boolean; run: Run }) {
  const [preview, setPreview] = useState<string>();
  const [previewError, setPreviewError] = useState('');
  const received = data?.transfers.slice().reverse().find((t) => t.peerId === peer?.id && t.fileName === item.name && t.direction === 'receive' && t.status === 'complete');
  async function loadPreview() {
    try { setPreview(await service.libraryPreview(local ? item.id : undefined, local ? undefined : received?.id)); }
    catch (error) { setPreviewError(error instanceof Error ? error.message : String(error)); }
  }
  return <article className="library-item">
    {preview ? <img src={preview} alt={item.name} /> : item.photo ? <Image size={36} aria-hidden /> : <File size={28} aria-hidden />}
    <strong>{item.name}</strong><span>{readableBytes(item.size)}</span>
    <div className="library-item-actions">
      {local ? <button className="text-button" disabled={disabled} onClick={() => void run({ action: 'remove_shared_file', itemId: item.id })}><Trash2 size={15} />Remove</button>
        : <button className="text-button" disabled={disabled || !peer || !peer.permissions.receiveFiles} onClick={() => { if (peer) void run({ action: 'download_shared_file', peerId: peer.id, itemId: item.id }); }}><Download size={15} />Download</button>}
      {item.photo && (local || received) && !preview && <button className="text-button" disabled={disabled} onClick={() => void loadPreview()}>Preview</button>}
    </div>{previewError && <span role="status">{previewError}</span>}
  </article>;
}

export default function Library({ photos, data, available, busy, run }: { photos: boolean; data?: Snapshot; available: boolean; busy: boolean; run: Run }) {
  const [source, setSource] = useState('local');
  const peers = data?.peers.filter((p) => p.paired) ?? [];
  const peer = peers.find((p) => p.id === source);
  const local = source === 'local';
  const page = data?.libraries?.find((p) => p.peerId === source);
  const connected = available && peer?.online === true;
  // Fetch on an explicit source change, including a reconnect. Polling supplies replies.
  useEffect(() => { if (!local && connected) void run({ action: 'browse_library', peerId: source, offset: 0 }); }, [local, connected, source, run]);
  const items = (local ? data?.sharedItems ?? [] : page?.items ?? []).filter((item) => !photos || item.photo);
  return <section className="panel library-panel">
    <div className="section-heading"><h2>{photos ? 'Shared photos' : 'Shared files'}</h2><select aria-label="Browse files on" value={source} onChange={(event) => setSource(event.target.value)}>
      <option value="local">This computer</option>{peers.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
    </select></div>
    <p className="muted-text">{local ? 'Add files to share, then enable Share my library for each device allowed to browse them. Copies are stored on this computer.' : 'Browse the files this device has chosen to share. Download photos to preview them.'}</p>
    <div className="library-toolbar">{local
      ? <button className="button primary" disabled={!available || busy} onClick={() => void run(() => service.publishLibraryFiles(photos))}><Plus size={16} />{photos ? 'Add photos' : 'Add files'}</button>
      : <><button className="button secondary" disabled={!connected || busy} onClick={() => void run({ action: 'browse_library', peerId: source, offset: 0 })}><RefreshCw size={16} />Refresh</button>
        {page?.nextOffset != null && <button className="button secondary" disabled={!connected || busy} onClick={() => void run({ action: 'browse_library', peerId: source, offset: page.nextOffset! })}>Next page</button>}</>}
    </div>
    {!local && !connected && <p role="status">Connect to this device to browse its files.</p>}
    {page?.loading && !local && <p role="status">Loading shared files…</p>}
    {page?.error && !local && <p role="alert">{page.error}</p>}
    <div className={`library-grid ${photos ? 'photo-library' : ''}`}>{items.map((item) => <LibraryItem key={`${source}:${item.id}`} item={item} local={local} peer={peer} data={data} disabled={!available || busy || (!local && !connected)} run={run} />)}</div>
    {!items.length && !page?.loading && <p className="small-muted">{photos ? 'No shared photos on this page.' : 'No shared files.'}</p>}
  </section>;
}
