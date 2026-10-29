import { useCallback, useEffect, useRef, useState } from 'react';
import { batchActive, friendlyError } from './model';
import type { BatchEnvelope } from './model';
import * as service from './service';

const empty: BatchEnvelope = { revision: -1, picking: false, batch: null };

// Native owns paths and transfer dispatch. This hook only observes receipts;
// a slow poll cannot overwrite a newer selection or cancellation response.
export function useFileQueue() {
  const [envelope, setEnvelope] = useState<BatchEnvelope>(empty);
  const [selecting, setSelecting] = useState(false);
  const [cancelling, setCancelling] = useState(false);
  const [error, setError] = useState('');
  const latest = useRef(empty);
  const selectingRef = useRef(false);
  const cancellingRef = useRef(false);
  const polling = useRef(false);
  const mounted = useRef(true);
  const accept = useCallback((next: BatchEnvelope) => {
    if (mounted.current && next.revision > latest.current.revision) {
      latest.current = next;
      setEnvelope(next);
    }
  }, []);
  const refresh = useCallback(async () => {
    if (!service.nativeAvailable || polling.current) return;
    polling.current = true;
    try { accept(await service.batchSnapshot()); }
    catch (failure) { if (mounted.current) setError(friendlyError(failure)); }
    finally { polling.current = false; }
  }, [accept]);
  useEffect(() => {
    mounted.current = true;
    void refresh();
    const visible = () => { if (!document.hidden) void refresh(); };
    document.addEventListener('visibilitychange', visible);
    return () => { mounted.current = false; document.removeEventListener('visibilitychange', visible); };
  }, [refresh]);
  const watching = selecting || envelope.picking || batchActive(envelope.batch);
  useEffect(() => {
    if (!watching) return;
    let timer: number | undefined;
    const sync = () => {
      if (timer !== undefined) window.clearInterval(timer);
      timer = document.hidden ? undefined : window.setInterval(() => void refresh(), 1000);
    };
    sync();
    document.addEventListener('visibilitychange', sync);
    return () => { if (timer !== undefined) window.clearInterval(timer); document.removeEventListener('visibilitychange', sync); };
  }, [watching, refresh]);
  async function choose(peerId: string, folder = false): Promise<boolean> {
    if (selectingRef.current || latest.current.picking || batchActive(latest.current.batch)) return false;
    const previousId = latest.current.batch?.id;
    selectingRef.current = true; setSelecting(true); setError('');
    try {
      const next = await (folder ? service.selectFolder(peerId) : service.selectFiles(peerId));
      accept(next);
      return next.batch !== null && next.batch.id !== previousId;
    } catch (failure) { if (mounted.current) setError(friendlyError(failure)); return false; }
    finally { selectingRef.current = false; if (mounted.current) setSelecting(false); }
  }
  async function cancel() {
    const batch = latest.current.batch;
    if (!batchActive(batch) || !batch || cancellingRef.current) return;
    cancellingRef.current = true; setCancelling(true); setError('');
    try { accept(await service.cancelBatch(batch.id)); }
    catch (failure) { if (mounted.current) setError(friendlyError(failure)); }
    finally { cancellingRef.current = false; if (mounted.current) setCancelling(false); }
  }
  return { batch: envelope.batch, busy: selecting || envelope.picking || batchActive(envelope.batch), selecting: selecting || envelope.picking, cancelling, error, choose, cancel, refresh };
}
