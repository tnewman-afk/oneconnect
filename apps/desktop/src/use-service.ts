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
  const acting = useRef(false);
  const actionVersion = useRef(0);
  const accept = useCallback((response: ServiceResponse) => {
    if (!response.ok) throw new Error(response.error || 'Something went wrong. Try again.');
    if (response.snapshot) setData(response.snapshot);
    setAvailable(true);
    return response;
  }, []);
  const refresh = useCallback(async () => {
    if (polling.current || acting.current || !service.nativeAvailable) return;
    polling.current = true;
    const version = actionVersion.current;
    try {
      const response = await service.snapshot();
      // A poll started before an action may carry its older permission state.
      if (version === actionVersion.current && !acting.current) { accept(response); setConnectionError(''); }
    }
    catch (failure) { if (version === actionVersion.current && !acting.current) { setAvailable(false); setConnectionError(friendlyError(failure)); } }
    finally { setLoading(false); polling.current = false; }
  }, [accept]);
  useEffect(() => {
    if (!service.nativeAvailable) return;
    let timer: number | undefined;
    const onVisible = () => {
      if (timer !== undefined) window.clearInterval(timer);
      timer = undefined;
      if (!document.hidden) { void refresh(); timer = window.setInterval(() => void refresh(), 2000); }
    };
    onVisible();
    document.addEventListener('visibilitychange', onVisible);
    return () => { if (timer !== undefined) window.clearInterval(timer); document.removeEventListener('visibilitychange', onVisible); };
  }, [refresh]);
  const run = useCallback(async (work: Action | (() => Promise<ServiceResponse>)): Promise<ServiceResponse | undefined> => {
    if (acting.current) return undefined;
    acting.current = true;
    actionVersion.current += 1;
    setBusy(true);
    try {
      const response = accept(await (typeof work === 'function' ? work() : service.perform(work)));
      setError('');
      return response;
    } catch (failure) { setError(friendlyError(failure)); return undefined; }
    finally { acting.current = false; setBusy(false); }
  }, [accept]);
  return { data, available, loading, busy, error: error || connectionError, setError, refresh, run };
}
