import { useEffect, useState } from 'react';
import { Bluetooth, LoaderCircle } from 'lucide-react';
import * as service from './service';
import { t } from './i18n';

interface BluetoothDevice { address: string; name: string; state: 'idle' | 'connecting' | 'connected' | 'failed'; error?: string | null }
interface BluetoothList { available: boolean; enabled: boolean; devices: BluetoothDevice[] }

function parseList(json: string): BluetoothList {
  const list = JSON.parse(json);
  if (typeof list?.available !== 'boolean' || typeof list.enabled !== 'boolean' || !Array.isArray(list.devices)
    || !list.devices.every((device: BluetoothDevice) => typeof device?.address === 'string' && typeof device.name === 'string'
      && ['idle', 'connecting', 'connected', 'failed'].includes(device.state)
      && (device.error == null || typeof device.error === 'string'))) throw new Error('Invalid Bluetooth device list');
  return list;
}

/**
 * Add device › Over Bluetooth: devices paired in the system's Bluetooth
 * settings. Connecting starts the usual pairing (compare codes) over
 * Bluetooth, so two devices that never shared a network can be added.
 */
export default function BluetoothDevices({ available, disabled, onConnecting }: { available: boolean; disabled: boolean; onConnecting: (attempt: string) => void }) {
  const [list, setList] = useState<BluetoothList>();
  const [error, setError] = useState('');
  const [stale, setStale] = useState(false);
  const [pending, setPending] = useState<string>();
  useEffect(() => {
    if (!available) return;
    let active = true;
    let loading = false;
    const load = async () => {
      if (loading || document.hidden) return;
      loading = true;
      try {
        const response = await service.perform({ action: 'bluetooth_devices' });
        if (!active) return;
        if (!response?.ok || !response.result) { setStale(true); return; }
        setList(parseList(response.result));
        setStale(false);
      } catch { if (active) setStale(true); }
      finally { loading = false; }
    };
    void load();
    document.addEventListener('visibilitychange', load);
    const timer = setInterval(() => void load(), 2000);
    return () => { active = false; clearInterval(timer); document.removeEventListener('visibilitychange', load); };
  }, [available]);
  if (!available || (!stale && !list?.available)) return null;
  async function connect(device: BluetoothDevice) {
    setError('');
    setPending(device.address);
    try {
      const response = await service.perform({ action: 'bluetooth_connect', address: device.address });
      if (!response.ok) { setError(response.error || t('bluetooth.failed', { device: device.name })); return; }
      // Older services still show incoming requests for manual review.
      if (response.result) onConnecting(response.result);
    } catch { setError(t('bluetooth.failed', { device: device.name })); }
    finally { setPending(undefined); }
  }
  return <section className="bluetooth-devices" aria-labelledby="bluetooth-heading">
    <div className="section-label"><span id="bluetooth-heading">{t('bluetooth.over')}</span></div>
    {stale || !list ? <p className="small-muted" role="status">{t('bluetooth.unavailable')}</p>
      : !list.enabled ? <p className="small-muted">{t('bluetooth.offHere')}</p>
      : !list.devices.length ? <p className="small-muted">{t('bluetooth.none')}</p>
      : <div className="nearby-list">{list.devices.map((device) => <div key={device.address} className="nearby-device">
        <span className="device-icon"><Bluetooth size={19} /></span>
        <span><strong>{device.name || device.address}</strong><small>{device.state === 'failed' ? device.error : device.state === 'connecting' ? t('bluetooth.connecting') : device.state === 'connected' ? t('bluetooth.connected') : t('bluetooth.paired')}</small></span>
        <button className="button small primary" aria-label={t('bluetooth.connectNamed', { device: device.name || device.address })} disabled={disabled || !!pending || device.state === 'connecting' || device.state === 'connected'} onClick={() => void connect(device)}>
          {pending === device.address || device.state === 'connecting' ? <LoaderCircle size={15} className="spin" /> : null}{t('bluetooth.connect')}</button>
      </div>)}</div>}
    {!stale && list?.enabled && <small className="small-muted">{t('bluetooth.pairHelp')}</small>}
    {error && <p className="error-text" role="alert">{error}</p>}
  </section>;
}
