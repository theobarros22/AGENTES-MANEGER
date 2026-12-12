import { useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useNavigate } from 'react-router-dom';
import { CornerDownLeft, FolderGit2, LayoutGrid, ListChecks, MessageSquare, Search } from 'lucide-react';
import { central, Overview } from '../../pages/central/api';
import { ACTIVE, call, TaskView } from '../../pages/orchestration/shared';
import { samePath } from '../../pages/central/agentTask';
import { PaletteItem, PaletteKind, search } from './match';

const PAGES: { path: string; key: string; fallback: string }[] = [
    { path: '/', key: 'nav.central', fallback: 'Central' },
    { path: '/?v=projects', key: 'central.nav.all_projects', fallback: 'Todos os projetos' },
    { path: '/?v=agent', key: 'central.nav.agent', fallback: 'Agentes trabalhando' },
    { path: '/?v=chat', key: 'central.chat.new', fallback: 'Nova conversa' },
    { path: '/?v=connections', key: 'central.nav.connections', fallback: 'Conexões' },
    { path: '/dashboard', key: 'nav.dashboard', fallback: 'Painel' },
    { path: '/accounts', key: 'nav.accounts', fallback: 'Contas' },
    { path: '/native-agents', key: 'nav.native_agents', fallback: 'Agentes' },
    { path: '/orchestration', key: 'nav.orchestration', fallback: 'Orquestração' },
    { path: '/api-proxy', key: 'nav.proxy', fallback: 'Proxy da API' },
    { path: '/monitor', key: 'nav.call_records', fallback: 'Registros' },
    { path: '/ui-generator', key: 'nav.ui_generator', fallback: 'Gerador de UI' },
    { path: '/token-stats', key: 'nav.token_stats', fallback: 'Estatísticas de tokens' },
    { path: '/security', key: 'nav.security', fallback: 'Segurança' },
    { path: '/settings', key: 'nav.settings', fallback: 'Configurações' },
];

const ICONS: Record<PaletteKind, typeof Search> = { page: LayoutGrid, project: FolderGit2, chat: MessageSquare, task: ListChecks };

/** Busca rápida (Ctrl+K / Cmd+K): páginas, projetos, conversas e tarefas num lugar só. */
export default function CommandPalette() {
    const { t } = useTranslation();
    const navigate = useNavigate();
    const [open, setOpen] = useState(false);
    const [query, setQuery] = useState('');
    const [index, setIndex] = useState(0);
    const [data, setData] = useState<{ overview: Overview | null; tasks: TaskView[]; orqProjects: { id: string; repoRoot: string }[] }>({ overview: null, tasks: [], orqProjects: [] });
    const inputRef = useRef<HTMLInputElement>(null);

    useEffect(() => {
        const onKey = (e: KeyboardEvent) => {
            if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
                e.preventDefault();
                setOpen(o => !o);
            }
        };
        const onOpen = () => setOpen(true);
        window.addEventListener('keydown', onKey);
        window.addEventListener('open-command-palette', onOpen);
        return () => {
            window.removeEventListener('keydown', onKey);
            window.removeEventListener('open-command-palette', onOpen);
        };
    }, []);

    useEffect(() => {
        if (!open) return;
        setQuery('');
        setIndex(0);
        setTimeout(() => inputRef.current?.focus(), 0);
        // Cada fonte carrega sozinha: se uma falhar (ex.: orquestração desligada), o resto aparece.
        central<Overview>('overview').then(overview => setData(d => ({ ...d, overview }))).catch(() => undefined);
        call<{ tasks: TaskView[]; projects: { id: string; repoRoot: string }[] }>({ action: 'list' })
            .then(list => setData(d => ({ ...d, tasks: list.tasks ?? [], orqProjects: list.projects ?? [] })))
            .catch(() => undefined);
    }, [open]);

    const items = useMemo<PaletteItem[]>(() => {
        const out: PaletteItem[] = PAGES.map(p => ({ kind: 'page', id: p.path, title: t(p.key, p.fallback), to: p.path }));
        const projects = data.overview?.projects ?? [];
        for (const p of projects) {
            out.push({ kind: 'project', id: p.id, title: p.name, subtitle: p.path, to: `/?v=project&p=${encodeURIComponent(p.id)}`, boost: 2 });
        }
        for (const c of data.overview?.conversations ?? []) {
            const project = projects.find(p => p.id === c.project_id);
            out.push({ kind: 'chat', id: c.id, title: c.title, subtitle: project?.name, to: `/?v=chat&c=${encodeURIComponent(c.id)}` });
        }
        for (const task of data.tasks) {
            const root = data.orqProjects.find(o => o.id === task.projectId)?.repoRoot;
            const project = root ? projects.find(p => samePath(p.path, root)) : undefined;
            out.push({
                kind: 'task',
                id: task.id,
                title: task.candidateLabel ? `${task.candidateLabel} · ${task.title}` : task.title,
                subtitle: `${task.stageLabel}${project ? ` · ${project.name}` : ''}`,
                to: project ? `/?v=project&p=${encodeURIComponent(project.id)}` : '/orchestration',
                boost: ACTIVE.includes(task.stage) || task.stage === 'waiting_user' ? 3 : 0,
            });
        }
        return out;
    }, [data, t]);

    const results = useMemo(() => search(items, query), [items, query]);
    useEffect(() => { setIndex(0); }, [query]);

    if (!open) return null;

    const go = (item: PaletteItem | undefined) => {
        if (!item) return;
        setOpen(false);
        navigate(item.to);
    };

    const kindLabel: Record<PaletteKind, string> = {
        page: t('palette.kind_page', 'Página'),
        project: t('palette.kind_project', 'Projeto'),
        chat: t('palette.kind_chat', 'Conversa'),
        task: t('palette.kind_task', 'Tarefa'),
    };

    return (
        <div className="fixed inset-0 z-[10000] flex items-start justify-center pt-[12vh] bg-black/50" onMouseDown={() => setOpen(false)}>
            <div
                role="dialog"
                aria-modal="true"
                aria-label={t('palette.title', 'Busca rápida')}
                className="w-full max-w-xl rounded-xl border border-gray-200 dark:border-base-300 bg-white dark:bg-base-100 shadow-xl overflow-hidden"
                onMouseDown={e => e.stopPropagation()}
            >
                <div className="flex items-center gap-2 px-4 border-b border-gray-200 dark:border-base-300">
                    <Search size={16} className="text-gray-400" />
                    <input
                        ref={inputRef}
                        value={query}
                        onChange={e => setQuery(e.target.value)}
                        onKeyDown={e => {
                            if (e.key === 'Escape') setOpen(false);
                            else if (e.key === 'ArrowDown') { e.preventDefault(); setIndex(i => Math.min(i + 1, results.length - 1)); }
                            else if (e.key === 'ArrowUp') { e.preventDefault(); setIndex(i => Math.max(i - 1, 0)); }
                            else if (e.key === 'Enter') { e.preventDefault(); go(results[index]); }
                        }}
                        placeholder={t('palette.placeholder', 'Buscar projetos, conversas, tarefas e páginas')}
                        className="flex-1 bg-transparent py-3 text-sm outline-none text-gray-900 dark:text-gray-100"
                    />
                    <kbd className="text-[10px] text-gray-500 border border-gray-300 dark:border-base-300 rounded px-1">Esc</kbd>
                </div>
                <div className="max-h-[50vh] overflow-y-auto py-1" role="listbox">
                    {results.length === 0 && <div className="px-4 py-6 text-sm text-gray-500 text-center">{t('palette.empty', 'Nada encontrado.')}</div>}
                    {results.map((item, i) => {
                        const Icon = ICONS[item.kind];
                        return (
                            <button
                                key={`${item.kind}:${item.id}`}
                                role="option"
                                aria-selected={i === index}
                                onMouseEnter={() => setIndex(i)}
                                onClick={() => go(item)}
                                className={`w-full flex items-center gap-3 px-4 py-2 text-left ${i === index ? 'bg-gray-100 dark:bg-base-200' : ''}`}
                            >
                                <Icon size={14} className="text-gray-400 shrink-0" />
                                <span className="min-w-0 flex-1">
                                    <span className="block truncate text-sm text-gray-900 dark:text-gray-100">{item.title}</span>
                                    {item.subtitle && <span className="block truncate text-[11px] text-gray-500">{item.subtitle}</span>}
                                </span>
                                <span className="text-[10px] uppercase tracking-wide text-gray-500">{kindLabel[item.kind]}</span>
                                {i === index && <CornerDownLeft size={12} className="text-gray-400" />}
                            </button>
                        );
                    })}
                </div>
                <div className="px-4 py-2 border-t border-gray-200 dark:border-base-300 text-[11px] text-gray-500">
                    {t('palette.hint', '↑↓ para escolher, Enter para abrir. Filtros: @ projetos, # tarefas, > conversas, / páginas.')}
                </div>
            </div>
        </div>
    );
}
