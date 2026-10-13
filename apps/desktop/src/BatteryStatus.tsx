import { Zap } from 'lucide-react';
import { currentBattery } from './model';
import type { Peer } from './model';

export default function BatteryStatus({ peer, available, detail = false }: { peer: Peer; available: boolean; detail?: boolean }) {
  const battery = currentBattery(available, peer);
  if (!battery) return null;
  const low = battery.level <= 20 && !battery.charging;
  const status = battery.charging ? 'Charging' : low ? 'Low battery' : '';
  return <span className={`battery-status ${detail ? 'detail' : ''} ${low ? 'low' : ''}`} role="img" aria-label={`Battery ${battery.level}%${status ? `, ${status.toLowerCase()}` : ''}`}>
    <span className="battery-gauge" aria-hidden="true"><span className="battery-fill" style={{ width: `${battery.level}%` }} /></span>
    <span aria-hidden="true">{battery.level}%</span>
    {battery.charging ? <Zap size={12} aria-hidden="true" /> : null}
    {detail && status ? <span className="battery-description" aria-hidden="true">{status}</span> : null}
  </span>;
}
