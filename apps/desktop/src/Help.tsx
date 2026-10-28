import { useCallback, useEffect, useState } from 'react';
import { AlertTriangle, CheckCircle2, CircleHelp, LoaderCircle, RefreshCw, XCircle } from 'lucide-react';
import { Modal } from './components';
import type { Snapshot } from './model';
import * as service from './service';
import type { NetworkReport } from './service';
import { t } from './i18n';
import type { PlainKey } from './i18n';

type Result = 'ok' | 'warning' | 'problem' | 'unknown';
interface Check { id: string; result: Result; title: string; detail: string }

/** Real checks, explained in plain words (plan §6.8). */
export function connectionChecks(available: boolean, data: Snapshot | undefined, addresses: string[] | null, report: NetworkReport | null): Check[] {
  const checks: Check[] = [];
  const add = (id: string, result: Result, title: string, detail: string) => checks.push({ id, result, title, detail });
  add('service', available ? 'ok' : 'problem', t('checks.service'), available ? t('checks.serviceOk') : t('checks.serviceProblem'));
  if (addresses === null) add('network', 'unknown', t('checks.network'), t('checks.networkUnknown'));
  else add('network', addresses.length ? 'ok' : 'problem', t('checks.network'), addresses.length ? t('checks.networkOk', { addresses: addresses.join(', ') }) : t('checks.networkProblem'));
  if (data) add('discovery', data.discoveryRunning ? 'ok' : 'warning', t('checks.discovery'), data.discoveryRunning ? t('checks.discoveryOk') : t('checks.discoveryProblem'));
  if (data?.localDevice.port) add('port', 'ok', t('checks.port'), t('checks.portOk', { port: data.localDevice.port }));
  if (report?.networkProfile) add('profile', report.networkProfile === 'public' ? 'problem' : 'ok', t('checks.profile'), report.networkProfile === 'public' ? t('checks.profilePublic') : t('checks.profileOk'));
  if (report && report.firewallRule !== null) add('firewall', report.firewallRule ? 'ok' : 'warning', t('checks.firewall'), report.firewallRule ? t('checks.firewallOk') : t('checks.firewallMissing'));
  if (report?.tailscale) add('tailscale', 'ok', t('checks.tailscale'), t('checks.tailscaleOk'));
  const peers = data?.peers.filter((peer) => peer.paired) ?? [];
  if (peers.length && data?.discoveryRunning && !peers.some((peer) => peer.online)) add('isolation', 'warning', t('checks.isolation'), t('checks.isolationDetail'));
  return checks;
}
const RESULT_LABEL: Record<Result, PlainKey> = { ok: 'checks.resultOk', warning: 'checks.resultWarning', problem: 'checks.resultProblem', unknown: 'checks.resultUnknown' };
const icons: Record<Result, typeof CheckCircle2> = { ok: CheckCircle2, warning: AlertTriangle, problem: XCircle, unknown: CircleHelp };

export function ConnectionHelp({ available, data, onClose }: { available: boolean; data?: Snapshot; onClose: () => void }) {
  const [addresses, setAddresses] = useState<string[] | null>(null);
  const [report, setReport] = useState<NetworkReport | null>(null);
  const [running, setRunning] = useState(false);
  const run = useCallback(async () => {
    setRunning(true);
    const [found, network] = await Promise.allSettled([service.connectionAddresses(), service.networkReport()]);
    setAddresses(found.status === 'fulfilled' ? found.value : null);
    setReport(network.status === 'fulfilled' ? network.value : null);
    setRunning(false);
  }, []);
  useEffect(() => { void run(); }, [run]);
  const checks = connectionChecks(available, data, addresses, report);
  return <Modal title={t('help.connectionHelp')} subtitle={t('help.connectionHelpShort')} onClose={onClose} wide>
    <ul className="check-list" aria-busy={running || undefined}>{checks.map((check) => { const Icon = icons[check.result]; return <li key={check.id} className={`check ${check.result}`}><Icon size={19} aria-hidden="true" /><div><strong>{check.title}<span className="visually-hidden">{t(RESULT_LABEL[check.result])}</span></strong><p>{check.detail}</p></div></li>; })}</ul>
    <div className="modal-actions"><button className="button secondary" disabled={running} onClick={() => void run()}>{running ? <LoaderCircle size={16} className="spin" /> : <RefreshCw size={16} />}{t('action.checkAgain')}</button></div>
  </Modal>;
}

export const SHORTCUTS: Array<[string, PlainKey]> = [['Ctrl K', 'shortcut.palette'], ['Ctrl N', 'shortcut.add'], ['Ctrl O', 'shortcut.sendFiles'], ['Ctrl Shift V', 'shortcut.sendClipboard'], ['Ctrl Alt V', 'shortcut.globalClipboard'], ['Ctrl 1…9', 'shortcut.switch'], ['Ctrl ,', 'shortcut.settings'], ['Ctrl + / − / 0', 'shortcut.zoom'], ['F1', 'shortcut.help'], ['Esc', 'shortcut.close']];
export function Shortcuts({ onClose }: { onClose: () => void }) {
  return <Modal title={t('help.shortcuts')} onClose={onClose}><dl className="shortcut-list">{SHORTCUTS.map(([keys, label]) => <div key={keys}><dt><kbd>{keys}</kbd></dt><dd>{t(label)}</dd></div>)}</dl></Modal>;
}
