import { useEffect, useState } from 'react';
import { Bluetooth, LoaderCircle } from 'lucide-react';
import * as service from './service';
import { t } from './i18n';

interface BluetoothDevice { address: string; name: string; state: 'idle' | 'connecting' | 'connected' | 'failed'; error?: string | null }
interface BluetoothList { available: boolean; enabled: boolean; devices: BluetoothDevice[] }

/**
 * Add device › Over Bluetooth: devices paired in the system's Bluetooth
 * settings. Connecting starts the usual pairing (compare codes) over
 * Bluetooth, so two devices that never shared a network can be added.
 */
export default function BluetoothDevices({ available, disabled, onConnecting }: { available: boolean; disabled: boolean; onConnecting: () => void }) {
  const [list, setList] = useState<BluetoothList>();
  const [error, setError] = useState('');
  useEffect(() => {
    if (!available) return;
    let active = true;
    const load = async () => {
      const response = await service.perform({ action: 'bluetooth_devices' }).catch(() => undefined);
      if (!active || !response?.ok || !response.result) return;
      try { setList(JSON.parse(response.result) as BluetoothList); } catch { /* a newer service may answer differently */ }
    };
    void load();
    // States change while connecting; the list is short, so a light poll is enough.
    const timer = setInterval(() => void load(), 2000);
    return () => { active = false; clearInterval(timer); };
  }, [available]);
  if (!available || !list?.available) return null;
  async function connect(device: BluetoothDevice) {
    setError('');
    const response = await service.perform({ action: 'bluetooth_connect', address: device.address }).catch(() => undefined);
    if (!response?.ok) { setError(response?.error || t('bluetooth.failed', { device: device.name })); return; }
    onConnecting();
  }
  return <section className="bluetooth-devices" aria-labelledby="bluetooth-heading">
    <div className="section-label"><span id="bluetooth-heading">{t('bluetooth.over')}</span></div>
    {!list.enabled ? <p className="small-muted">{t('bluetooth.offHere')}</p>
      : !list.devices.length ? <p className="small-muted">{t('bluetooth.none')}</p>
      : <div className="nearby-list">{list.devices.map((device) => <div key={device.address} className="nearby-device">
        <span className="device-icon"><Bluetooth size={19} /></span>
        <span><strong>{device.name || device.address}</strong><small>{device.state === 'failed' ? device.error : device.state === 'connecting' ? t('bluetooth.connecting') : device.state === 'connected' ? t('bluetooth.connected') : t('bluetooth.paired')}</small></span>
        <button className="button small primary" aria-label={t('bluetooth.connectNamed', { device: device.name || device.address })} disabled={disabled || device.state === 'connecting' || device.state === 'connected'} onClick={() => void connect(device)}>
          {device.state === 'connecting' ? <LoaderCircle size={15} className="spin" /> : null}{t('bluetooth.connect')}</button>
      </div>)}</div>}
    <small className="small-muted">{t('bluetooth.help')}</small>
    {error && <p className="error-text" role="alert">{error}</p>}
  </section>;
}
