import { useEffect, useMemo, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { Search } from 'lucide-react';
import { t } from './i18n';

export interface Command { id: string; label: string; group: string; icon: ReactNode; keywords?: string; shortcut?: string; disabled?: boolean; run: () => void }

/** Ctrl+K: devices, actions and settings in one searchable list. */
export default function CommandPalette({ commands, onClose }: { commands: Command[]; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);
  useEffect(() => { const current = dialog.current; current?.showModal(); return () => current?.close(); }, []);
  const results = useMemo(() => {
    const words = query.toLowerCase().split(/\s+/).filter(Boolean);
    return commands.filter((command) => !command.disabled && words.every((word) => `${command.label} ${command.group} ${command.keywords ?? ''}`.toLowerCase().includes(word)));
  }, [commands, query]);
  useEffect(() => { setActive(0); }, [query]);
  const choose = (command: Command | undefined) => { if (!command) return; onClose(); command.run(); };
  const optionId = (index: number) => `command-${results[index]?.id}`;
  return <dialog ref={dialog} className="modal palette" aria-label={t('palette.title')} onCancel={(event) => { event.preventDefault(); onClose(); }} onClick={(event) => { if (event.target === event.currentTarget) onClose(); }}>
    <div className="palette-search"><Search size={18} aria-hidden="true" /><input role="combobox" aria-expanded="true" aria-controls="palette-list" aria-autocomplete="list" aria-activedescendant={results.length ? optionId(active) : undefined} aria-label={t('palette.title')} placeholder={t('palette.placeholder')} value={query} autoFocus onChange={(event) => setQuery(event.target.value)} onKeyDown={(event) => {
      if (event.key === 'ArrowDown') { event.preventDefault(); setActive((index) => Math.min(results.length - 1, index + 1)); }
      if (event.key === 'ArrowUp') { event.preventDefault(); setActive((index) => Math.max(0, index - 1)); }
      if (event.key === 'Enter') { event.preventDefault(); choose(results[active]); }
    }} /></div>
    <ul id="palette-list" role="listbox" aria-label={t('palette.results')} className="palette-list">{results.map((command, index) => <li key={command.id} id={optionId(index)} role="option" aria-selected={index === active} className={index === active ? 'active' : ''} onMouseEnter={() => setActive(index)} onClick={() => choose(command)}>
      <span className="palette-icon" aria-hidden="true">{command.icon}</span><span className="palette-label">{command.label}</span><span className="palette-group">{command.group}</span>{command.shortcut && <kbd>{command.shortcut}</kbd>}
    </li>)}</ul>
    {!results.length && <p className="palette-empty" role="status">{t('palette.empty')}</p>}
  </dialog>;
}
