import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ArrowUp, FolderGit2, Folder, HardDrive, Loader2, Plus, Search } from 'lucide-react';
import { central, DirEntry, Drive, errorText } from './api';

interface Props {
    /** Adiciona a pasta como projeto. */
    onAdd: (path: string) => void;
    /** Procura repositórios git abaixo da pasta, com a profundidade escolhida. */
    onScan: (path: string, depth: number) => void;
    busy: boolean;
}

/** Navega por qualquer unidade do computador para escolher pastas de projeto. */
export default function FolderBrowser({ onAdd, onScan, busy }: Props) {
    const { t } = useTranslation();
    const [drives, setDrives] = useState<Drive[]>([]);
    const [path, setPath] = useState<string | null>(null);
    const [parent, setParent] = useState<string | null>(null);
    const [entries, setEntries] = useState<DirEntry[]>([]);
    const [typed, setTyped] = useState('');
    const [depth, setDepth] = useState(3);
    const [loading, setLoading] = useState(false);
    const [error, setError] = useState<string | null>(null);

    useEffect(() => {
        central<{ drives: Drive[] }>('drives_list')
            .then(r => {
                setDrives(r.drives);
                if (r.drives[0]) void open(r.drives[0].path);
            })
            .catch(e => setError(errorText(e)));
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);

    const open = async (p: string) => {
        setLoading(true);
        setError(null);
        try {
            const r = await central<{ path: string; parent: string | null; entries: DirEntry[] }>('fs_list', { path: p });
            setPath(r.path);
            setTyped(r.path);
            setParent(r.parent);
            setEntries(r.entries);
        } catch (e) {
            setError(errorText(e));
        } finally {
            setLoading(false);
        }
    };

    return (
        <div className="rounded-xl border border-gray-200 dark:border-base-300 bg-white dark:bg-base-100">
            <div className="flex flex-wrap items-center gap-2 px-3 py-2 border-b border-gray-200 dark:border-base-300">
                {drives.map(d => (
                    <button
                        key={d.path}
                        onClick={() => open(d.path)}
                        className={`inline-flex items-center gap-1 rounded-full px-3 py-1 text-xs border ${path && path.toLowerCase().startsWith(d.path.toLowerCase()) && d.path.length > 1 ? 'border-blue-500 text-blue-600 dark:text-white' : 'border-gray-200 dark:border-base-300 text-gray-600 dark:text-gray-300'}`}
                    >
                        <HardDrive size={12} /> {d.label}
                    </button>
                ))}
            </div>
            <div className="flex items-center gap-2 px-3 py-2">
                <button onClick={() => parent && open(parent)} disabled={!parent || loading} className="btn btn-xs btn-ghost" title={t('central.browser.up', 'Pasta acima')}>
                    <ArrowUp size={14} />
                </button>
                <form className="flex-1" onSubmit={e => { e.preventDefault(); if (typed.trim()) void open(typed.trim()); }}>
                    <input value={typed} onChange={e => setTyped(e.target.value)} className="input input-xs input-bordered w-full font-mono" spellCheck={false} />
                </form>
                {loading && <Loader2 size={14} className="animate-spin text-gray-400" />}
            </div>
            {error && <div className="px-3 pb-2 text-xs text-red-500">{error}</div>}
            <div className="max-h-64 overflow-y-auto divide-y divide-gray-100 dark:divide-base-300 border-t border-gray-200 dark:border-base-300">
                {entries.length === 0 && !loading && <div className="px-3 py-2 text-xs text-gray-500">{t('central.browser.empty', 'Nenhuma subpasta.')}</div>}
                {entries.map(e => (
                    <div key={e.path} className="flex items-center gap-2 px-3 py-1.5 hover:bg-gray-50 dark:hover:bg-base-200">
                        <button onClick={() => open(e.path)} className="flex-1 min-w-0 flex items-center gap-2 text-left text-sm text-gray-800 dark:text-gray-200">
                            {e.is_git ? <FolderGit2 size={14} className="text-blue-500 shrink-0" /> : <Folder size={14} className="text-gray-400 shrink-0" />}
                            <span className="truncate">{e.name}</span>
                        </button>
                        {e.is_git && (
                            <button onClick={() => onAdd(e.path)} disabled={busy} className="btn btn-xs">
                                <Plus size={12} /> {t('central.projects.add', 'Adicionar')}
                            </button>
                        )}
                    </div>
                ))}
            </div>
            {path && (
                <div className="flex flex-wrap items-center gap-2 px-3 py-2 border-t border-gray-200 dark:border-base-300">
                    <button onClick={() => onAdd(path)} disabled={busy} className="btn btn-xs">
                        <Plus size={12} /> {t('central.browser.add_this', 'Adicionar esta pasta')}
                    </button>
                    <div className="flex-1" />
                    <label className="text-xs text-gray-500 flex items-center gap-1">
                        {t('central.browser.depth', 'Níveis')}
                        <select value={depth} onChange={e => setDepth(Number(e.target.value))} className="select select-xs select-bordered">
                            {[1, 2, 3, 4, 5].map(n => <option key={n} value={n}>{n}</option>)}
                        </select>
                    </label>
                    <button onClick={() => onScan(path, depth)} disabled={busy} className="btn btn-xs btn-primary">
                        {busy ? <Loader2 size={12} className="animate-spin" /> : <Search size={12} />} {t('central.browser.scan_here', 'Procurar repositórios aqui')}
                    </button>
                </div>
            )}
        </div>
    );
}
