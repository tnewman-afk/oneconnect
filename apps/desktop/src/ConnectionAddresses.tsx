import { useEffect, useState } from 'react';
import { Copy, LoaderCircle, RefreshCw, Wifi } from 'lucide-react';
import * as service from './service';

interface Props {
  available: boolean;
  port: number | undefined;
  onCopy: (address: string) => Promise<void>;
}

export default function ConnectionAddresses({ available, port, onCopy }: Props) {
  const [addresses, setAddresses] = useState<string[]>([]);
  const [loading, setLoading] = useState(false);
  const [failed, setFailed] = useState(false);
  const [refresh, setRefresh] = useState(0);
  const ready = available && Number.isInteger(port) && (port ?? 0) > 0 && (port ?? 0) <= 65535;

  useEffect(() => {
    let cancelled = false;
    setAddresses([]);
    setFailed(false);
    setLoading(ready);
    if (ready) {
      void service.connectionAddresses().then((next) => {
        if (!cancelled) setAddresses(next);
      }).catch(() => {
        if (!cancelled) setFailed(true);
      }).finally(() => {
        if (!cancelled) setLoading(false);
      });
    }
    return () => { cancelled = true; };
  }, [ready, refresh]);

  return <section className="connection-addresses" aria-label="Connect by address">
    <div className="connection-address-heading"><div><Wifi size={17} /><strong>Connect by address</strong></div><button className="icon-button" aria-label="Refresh network addresses" disabled={!ready || loading} onClick={() => setRefresh((current) => current + 1)}><RefreshCw size={16} /></button></div>
    <div aria-live="polite">
      {!ready ? <p>Start the connection service to see this computer’s addresses.</p> : loading ? <p className="connection-address-loading"><LoaderCircle size={14} className="spin" />Checking this computer’s network…</p> : failed ? <p>Couldn’t read this computer’s network addresses. Try again.</p> : addresses.length === 0 ? <p>No network address is available. Connect to a network, then refresh.</p> : <>
        <p>Enter one of these on your other device. Use an address on a network both devices can reach.</p>
        <ul>{addresses.map((address) => {
          const endpoint = `${address}:${port}`;
          return <li key={address}><code>{endpoint}</code><button className="icon-button" aria-label={`Copy ${endpoint}`} onClick={() => void onCopy(endpoint)}><Copy size={15} /></button></li>;
        })}</ul>
      </>}
    </div>
  </section>;
}
