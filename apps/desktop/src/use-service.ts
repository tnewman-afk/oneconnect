import { useCallback, useEffect, useRef, useState } from 'react';
import type { Action, ServiceResponse, Snapshot } from './model';
import { friendlyError } from './model';
import * as service from './service';

export function useService() {
  const [data, setData] = useState<Snapshot>();
  const [available, setAvailable] = useState(false);
  const [loading, setLoading] = useState(service.nativeAvailable);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [connectionError, setConnectionError] = useState('');
  const polling = useRef(false);
  const accept = useCallback((response: ServiceResponse) => {
    if (!response.ok) throw new Error(response.error || 'Something went wrong. Try again.');
    if (response.snapshot) setData(response.snapshot);
    setAvailable(true);
    return response;
  }, []);
  const refresh = useCallback(async () => {
    if (polling.current || !service.nativeAvailable) return;
    polling.current = true;
    try { accept(await service.snapshot()); setConnectionError(''); }
    catch (failure) { setAvailable(false); setConnectionError(friendlyError(failure)); }
    finally { setLoading(false); polling.current = false; }
  }, [accept]);
  useEffect(() => {
    if (!service.nativeAvailable) return;
    void refresh();
    const timer = window.setInterval(() => { if (!document.hidden) void refresh(); }, 2000);
    const onVisible = () => { if (!document.hidden) void refresh(); };
    document.addEventListener('visibilitychange', onVisible);
    return () => { window.clearInterval(timer); document.removeEventListener('visibilitychange', onVisible); };
  }, [refresh]);
  const run = useCallback(async (work: Action | (() => Promise<ServiceResponse>)): Promise<ServiceResponse | undefined> => {
    setBusy(true);
    try {
      const response = accept(await (typeof work === 'function' ? work() : service.perform(work)));
      setError('');
      return response;
    } catch (failure) { setError(friendlyError(failure)); return undefined; }
    finally { setBusy(false); }
  }, [accept]);
  return { data, available, loading, busy, error: error || connectionError, setError, refresh, run };
}
