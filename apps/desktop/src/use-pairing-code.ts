import { useCallback, useEffect, useRef, useState } from 'react';
import type { PairingCode } from './model';
import { friendlyError } from './model';
import * as service from './service';

export function usePairingCode(active: boolean) {
  const [code, setCode] = useState<PairingCode>();
  const [remaining, setRemaining] = useState(0);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');
  const owner = useRef(0);
  const current = useRef<string | undefined>(undefined);
  const deadline = useRef(0);
  const renew = useCallback(async () => {
    if (!active) return;
    const attempt = ++owner.current;
    const previous = current.current;
    current.current = undefined;
    setCode(undefined); setRemaining(0); setLoading(true); setError('');
    try {
      if (previous) await service.revokePairingCode(previous);
      if (attempt !== owner.current) return;
      const started = performance.now();
      const next = await service.createPairingCode();
      const validId = next && typeof next.id === 'string' && /^[a-f0-9]{32}$/.test(next.id);
      if (attempt !== owner.current) { if (validId) void service.revokePairingCode(next.id).catch(() => {}); return; }
      const width = Array.isArray(next?.modules) ? next.modules.length : 0;
      if (!validId || !Number.isInteger(next.expiresInSeconds) || next.expiresInSeconds < 1 || next.expiresInSeconds > 120
        || width < 21 || width > 129 || !next.modules.every(row => typeof row === 'string' && row.length === width && /^[01]+$/.test(row))) {
        if (validId) void service.revokePairingCode(next.id).catch(() => {});
        throw new Error('Couldn’t display this pairing code. Try a new code.');
      }
      current.current = next.id;
      deadline.current = started + next.expiresInSeconds * 1000;
      setCode(next);
      setRemaining(Math.max(0, Math.floor((deadline.current - performance.now()) / 1000)));
    } catch (failure) { if (attempt === owner.current) setError(friendlyError(failure)); }
    finally { if (attempt === owner.current) setLoading(false); }
  }, [active]);

  useEffect(() => {
    if (active) void renew();
    return () => {
      owner.current++;
      const id = current.current; current.current = undefined;
      if (id) void service.revokePairingCode(id).catch(() => {});
    };
  }, [active, renew]);

  useEffect(() => {
    if (!active || !code) return;
    let timer: number | undefined;
    const tick = () => {
      const seconds = Math.max(0, Math.floor((deadline.current - performance.now()) / 1000));
      setRemaining(seconds);
      if (!seconds && timer !== undefined) { window.clearInterval(timer); timer = undefined; }
      return seconds;
    };
    const visible = () => {
      if (timer !== undefined) window.clearInterval(timer);
      timer = undefined;
      if (tick() > 0 && !document.hidden) timer = window.setInterval(tick, 1000);
    };
    visible(); document.addEventListener('visibilitychange', visible);
    return () => { if (timer !== undefined) window.clearInterval(timer); document.removeEventListener('visibilitychange', visible); };
  }, [active, code]);
  return { code, remaining, loading, error, renew };
}
