import { useEffect, useState } from 'react';
import { File, Image, Plus, RefreshCw, Trash2 } from 'lucide-react';
import type { Peer, SharedItem, Snapshot } from './model';
import { readableBytes } from './model';
import * as service from './service';
import type { ServiceState } from './use-service';
import { t } from './i18n';
import DownloadButton from './DownloadButton';

type Service = Pick<ServiceState, 'run' | 'pending' | 'errorFor'>;
const LOCAL = 'shared-files';

function LibraryItem({ item, peer, data, available, service: state }: { item: SharedItem; peer?: Peer; data: Snapshot; available: boolean; service: Service }) {
  const [preview, setPreview] = useState<string>();
  const [previewError, setPreviewError] = useState('');
  const local = !peer;
  const received = data.transfers.slice().reverse().find((transfer) => transfer.peerId === peer?.id && transfer.fileName === item.name && transfer.direction === 'receive' && transfer.status === 'complete');
  const connected = available && (local || peer?.online === true);
  const downloadBlocked = peer && !peer.permissions.receiveFiles;
  async function loadPreview() {
    try { setPreview(await service.libraryPreview(local ? item.id : undefined, local ? undefined : received?.id)); }
    catch (error) { setPreviewError(error instanceof Error ? error.message : String(error)); }
  }
  return <li className="library-item">
    {preview ? <img src={preview} alt={item.name} /> : <span className="library-glyph" aria-hidden="true">{item.photo ? <Image size={30} /> : <File size={26} />}</span>}
    <strong>{item.name}</strong><span>{readableBytes(item.size)}</span>
    <div className="library-item-actions">
      {local ? <button className="text-button" disabled={!connected} aria-label={t('library.stopSharingNamed', { file: item.name })} onClick={() => void state.run({ action: 'remove_shared_file', itemId: item.id })}><Trash2 size={15} />{t('library.stopSharing')}</button>
        : peer && <DownloadButton peer={peer} data={data} fileName={item.name} label={t('library.downloadNamed', { file: item.name })} disabled={!connected || Boolean(downloadBlocked)} describedBy={downloadBlocked ? `blocked-${item.id}` : undefined}
          start={async () => Boolean((await state.run({ action: 'download_shared_file', peerId: peer.id, itemId: item.id }))?.ok)} />}
      {item.photo && (local || received) && !preview && <button className="text-button" disabled={!connected} onClick={() => void loadPreview()}>{t('library.preview')}</button>}
    </div>
    {downloadBlocked && <span id={`blocked-${item.id}`}>{t('library.downloadBlocked', { device: peer.name })}</span>}
    {previewError && <span role="status">{previewError}</span>}
  </li>;
}

/** Another device's shared files, or (without a peer) the files this PC shares. */
export default function Library({ photos, peer, data, available, service: state }: { photos: boolean; peer?: Peer; data: Snapshot; available: boolean; service: Service }) {
  const local = !peer;
  const page = peer ? data.libraries?.find((library) => library.peerId === peer.id) : undefined;
  const connected = available && (local || peer.online);
  const { run } = state;
  const peerId = peer?.id;
  // Fetch when the device or its connection changes; replies arrive as events.
  useEffect(() => { if (peerId && connected) void run({ action: 'browse_library', peerId, offset: 0 }); }, [peerId, connected, run]);
  const items = (local ? data.sharedItems ?? [] : page?.items ?? []).filter((item) => !photos || item.photo);
  const libraryError = local ? state.errorFor(LOCAL) : state.errorFor(`library:${peer.id}`);
  return <section className="library-panel" aria-label={local ? t('library.yours') : photos ? t('library.theirPhotos', { device: peer.name }) : t('library.theirFiles', { device: peer.name })}>
    <div className="library-toolbar">
      {local ? <button className="button small primary" disabled={!available} aria-busy={state.pending(LOCAL) || undefined} onClick={() => { if (!state.pending(LOCAL)) void run(() => service.publishLibraryFiles(false), LOCAL); }}><Plus size={16} />{t('library.add')}</button>
        : <><button className="button small secondary" disabled={!connected} onClick={() => void run({ action: 'browse_library', peerId: peer.id, offset: 0 })}><RefreshCw size={16} />{t('action.refresh')}</button>
          {page?.nextOffset != null && <button className="button small secondary" disabled={!connected} onClick={() => void run({ action: 'browse_library', peerId: peer.id, offset: page.nextOffset! })}>{t('library.more')}</button>}</>}
    </div>
    {local && <p className="muted-text">{t('library.localExplain')}</p>}
    {!local && !connected && <p role="status" className="muted-text">{t('library.offline', { device: peer.name })}</p>}
    {page?.loading && <p role="status" className="muted-text">{t('library.loading')}</p>}
    {(page?.error || libraryError) && <p role="alert" className="error-text">{page?.error || libraryError}</p>}
    {items.length > 0 && <ul className="library-grid">{items.map((item) => <LibraryItem key={`${peer?.id ?? 'local'}:${item.id}`} item={item} peer={peer} data={data} available={available} service={state} />)}</ul>}
    {!items.length && !page?.loading && <p className="small-muted">{photos ? t('library.noPhotos') : local ? t('library.noneLocal') : t('library.none', { device: peer.name })}</p>}
  </section>;
}
