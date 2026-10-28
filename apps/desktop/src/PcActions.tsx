import { useEffect, useState } from 'react';
import { FolderPlus, LoaderCircle, Plus, X } from 'lucide-react';
import * as native from './service';
import type { PcSettings } from './service';
import { t } from './i18n';

/** Settings › Quick actions and Shared folders: what allowed devices can run and browse here. */
export default function PcActions() {
  const [settings, setSettings] = useState<PcSettings>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [name, setName] = useState('');
  const [command, setCommand] = useState('');
  useEffect(() => {
    let active = true;
    native.pcSettings().then((value) => { if (active) setSettings(value); }, () => {});
    return () => { active = false; };
  }, []);
  const save = async (change: () => Promise<PcSettings>) => {
    setBusy(true);
    setError('');
    try { setSettings(await change()); return true; } catch (reason) { setError(String(reason)); return false; } finally { setBusy(false); }
  };
  if (!settings) return null;
  const folderName = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;
  return <>
    <section className="settings-section" aria-labelledby="settings-quick-actions"><h2 id="settings-quick-actions">{t('settings.quickActions')}</h2>
      <p className="muted-text">{t('settings.quickActionsHelp')}</p>
      <ul className="plain-list">{settings.commands.map((item, index) => <li key={`${item.name}-${index}`} className="setting-row"><div><strong>{item.name}</strong><p><code>{item.command}</code></p></div>
        <button className="icon-button" disabled={busy} aria-label={t('settings.removeCommand', { name: item.name })} onClick={() => void save(() => native.setPcSettings({ ...settings, commands: settings.commands.filter((_, i) => i !== index) }))}><X size={16} /></button></li>)}</ul>
      <form className="setting-row command-form" onSubmit={(event) => { event.preventDefault(); void save(() => native.setPcSettings({ ...settings, commands: [...settings.commands, { name: name.trim(), command: command.trim() }] })).then((saved) => { if (saved) { setName(''); setCommand(''); } }); }}>
        <label><span className="visually-hidden">{t('settings.commandName')}</span><input value={name} maxLength={40} placeholder={t('settings.commandName')} onChange={(event) => setName(event.target.value)} /></label>
        <label className="grow"><span className="visually-hidden">{t('settings.commandLine')}</span><input value={command} maxLength={2000} placeholder={t('settings.commandLine')} onChange={(event) => setCommand(event.target.value)} /></label>
        <button type="submit" className="button small secondary" disabled={busy || !name.trim() || !command.trim()}>{busy ? <LoaderCircle size={15} className="spin" /> : <Plus size={15} />}{t('settings.addCommand')}</button>
      </form>
    </section>
    <section className="settings-section" aria-labelledby="settings-shared-folders"><h2 id="settings-shared-folders">{t('settings.sharedFolders')}</h2>
      <p className="muted-text">{t('settings.sharedFoldersHelp')}</p>
      {settings.folders.length === 0 ? <p className="small-muted">{t('settings.noFolders')}</p> : <ul className="plain-list">{settings.folders.map((folder) => <li key={folder} className="setting-row"><div><strong>{folderName(folder)}</strong><p>{folder}</p></div>
        <button className="icon-button" disabled={busy} aria-label={t('settings.removeFolder', { name: folderName(folder) })} onClick={() => void save(() => native.setPcSettings({ ...settings, folders: settings.folders.filter((f) => f !== folder) }))}><X size={16} /></button></li>)}</ul>}
      <div className="setting-row"><div /><button className="button small secondary" disabled={busy} onClick={() => void save(native.addSharedFolder)}><FolderPlus size={15} />{t('settings.addFolder')}</button></div>
      {error && <p className="error-text" role="alert">{error}</p>}
    </section>
  </>;
}
