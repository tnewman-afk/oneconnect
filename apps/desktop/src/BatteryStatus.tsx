import { Zap } from 'lucide-react';
import { currentBattery } from './model';
import type { Peer } from './model';
import { t } from './i18n';

/** In a list row (compact) the row's own accessible name already says the level. */
export default function BatteryStatus({ peer, available, detail = false, compact = false }: { peer: Peer; available: boolean; detail?: boolean; compact?: boolean }) {
  const battery = currentBattery(available, peer);
  if (!battery) return null;
  const low = battery.level <= 20 && !battery.charging;
  const status = battery.charging ? t('battery.charging') : low ? t('battery.low') : '';
  const label = battery.charging ? t('battery.levelCharging', { level: battery.level }) : low ? t('battery.levelLow', { level: battery.level }) : t('battery.level', { level: battery.level });
  return <span className={`battery-status ${detail ? 'detail' : ''} ${compact ? 'compact' : ''} ${low ? 'low' : ''}`} role={compact ? undefined : 'img'} aria-hidden={compact || undefined} aria-label={compact ? undefined : label}>
    <span className="battery-gauge" aria-hidden="true"><span className="battery-fill" style={{ width: `${battery.level}%` }} /></span>
    <span aria-hidden="true">{t('battery.percent', { level: battery.level })}</span>
    {battery.charging ? <Zap size={12} aria-hidden="true" /> : null}
    {detail && status ? <span className="battery-description" aria-hidden="true">{status}</span> : null}
  </span>;
}
