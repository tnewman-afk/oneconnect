import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from 'react';
import type { Action, ServiceResponse } from './model';
import { friendlyError } from './model';
import * as service from './service';
import { ServiceStore } from './store';

/** One control or flow. Its pending state and error belong to it alone. */
export type ActionKey = string;
export function actionKey(action: Action): ActionKey {
  switch (action.action) {
    case 'set_permission': return `permission:${action.peerId}:${action.permission}`;
    case 'send_text': return `text:${action.peerId}:${action.kind}`;
    case 'approve_pairing': case 'reject_pairing': return `pairing:${action.requestId}`;
    case 'unpair': return `unpair:${action.peerId}`;
    case 'cancel_transfer': return `cancel:${action.transferId}`;
    case 'browse_library': case 'download_shared_file': return `library:${action.peerId}`;
    case 'remove_shared_file': return `library:local:${action.itemId}`;
    case 'media_command': return `media:${action.peerId}`;
    case 'request_grant': return `ask:${action.peerId}:${action.feature}`;
    case 'dismiss_grant_request': return `answer:${action.requestId}`;
    case 'test_connection': return `test:${action.peerId}`;
    default: return action.action;
  }
}
/** A cheap revision check when the window regains focus, and this often. */
const SAFETY_CHECK_MS = 60_000;

/**
 * Engine state pushed from the native host, kept in one revisioned store.
 * Actions run per control: others stay usable, and a control's pending
 * state lasts until the store reflects the revision that answered it.
 */
export function useService() {
  const [store] = useState(() => new ServiceStore());
  const state = useSyncExternalStore(store.subscribe, store.getState);
  const [loading, setLoading] = useState(service.nativeAvailable);
  const [pendingKeys, setPendingKeys] = useState<ReadonlySet<ActionKey>>(() => new Set());
  const [errors, setErrors] = useState<Readonly<Record<ActionKey, string>>>({});
  const inFlight = useRef(new Set<ActionKey>());
  const fetching = useRef(false);
  /** Fetch a full snapshot: on a gap, for Retry, or when the safety check differs. */
  const refresh = useCallback(async () => {
    if (!service.nativeAvailable || fetching.current) return;
    fetching.current = true;
    try {
      const response = await service.snapshot();
      if (!response.ok || !response.snapshot) throw new Error(response.error || 'The connection service isn’t responding.');
      store.accept({ type: 'snapshot', revision: response.revision ?? store.getState().revision, snapshot: response.snapshot });
    } catch (failure) { store.accept({ type: 'unavailable', error: friendlyError(failure) }); }
    finally { fetching.current = false; setLoading(false); }
  }, [store]);
  useEffect(() => { store.setGapHandler(() => void refresh()); }, [store, refresh]);
  useEffect(() => {
    if (!service.nativeAvailable) return;
    const stop = service.subscribe((frame) => { store.accept(frame); setLoading(false); });
    const check = async () => {
      if (document.hidden) return;
      try {
        const response = await service.perform({ action: 'revision' });
        if (response.ok && response.revision !== undefined && response.revision !== store.getState().revision) await refresh();
      } catch { /* The subscription reports outages itself. */ }
    };
    const timer = window.setInterval(() => void check(), SAFETY_CHECK_MS);
    window.addEventListener('focus', check);
    return () => { stop(); window.clearInterval(timer); window.removeEventListener('focus', check); };
  }, [store, refresh]);
  const setError = useCallback((key: ActionKey, message: string) => {
    setErrors((current) => {
      if ((current[key] ?? '') === message) return current;
      const next = { ...current };
      if (message) next[key] = message; else delete next[key];
      return next;
    });
  }, []);
  /**
   * Run one control's action. Other controls stay usable while it runs; only a
   * repeat of the same control is ignored until the first one finishes.
   */
  const run = useCallback(async (work: Action | (() => Promise<ServiceResponse>), key: ActionKey = typeof work === 'function' ? 'task' : actionKey(work)): Promise<ServiceResponse | undefined> => {
    if (inFlight.current.has(key)) return undefined;
    inFlight.current.add(key);
    setPendingKeys(new Set(inFlight.current));
    try {
      const response = await (typeof work === 'function' ? work() : service.perform(work));
      if (!response.ok) throw new Error(response.error || 'Something went wrong. Try again.');
      store.acceptResponse(response.revision, response.snapshot);
      setError(key, '');
      return response;
    } catch (failure) { setError(key, friendlyError(failure)); return undefined; }
    finally {
      inFlight.current.delete(key);
      setPendingKeys(new Set(inFlight.current));
    }
  }, [store, setError]);
  const pending = useCallback((key: ActionKey) => pendingKeys.has(key), [pendingKeys]);
  const errorFor = useCallback((key: ActionKey) => errors[key] ?? '', [errors]);
  const clearError = useCallback((key: ActionKey) => setError(key, ''), [setError]);
  /** Errors from keys that start with this prefix, e.g. one device's controls. */
  const errorsFor = useCallback((prefix: string) => Object.entries(errors).filter(([key]) => key.startsWith(prefix)).map(([, message]) => message), [errors]);
  return { data: state.snapshot, revision: state.revision, available: state.available, loading, busy: pendingKeys.size > 0, pending, errorFor, errorsFor, clearError, setError, connectionError: state.available ? '' : state.error, refresh, run };
}
export type ServiceState = ReturnType<typeof useService>;
export type Run = ServiceState['run'];
