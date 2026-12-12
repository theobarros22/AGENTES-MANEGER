import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Compass, FolderGit2, FolderOpen, FolderTree, GitBranch, Github, Loader2, MessageCircleQuestion, Plus, Search, Trash2, Zap } from 'lucide-react';
import { isTauri } from '../../utils/env';
import { central, errorText, GithubView, ProjectView, Repo, ScanHit } from './api';
import FolderBrowser from './FolderBrowser';
import { OrqData, projectStats } from './orq';
import { samePath } from './agentTask';

interface Props {
    projects: ProjectView[];
    github: GithubView;
    orq: OrqData;
    onChanged: () => void;
    onOpen: (projectId: string) => void;
    onConnectGithub: () => void;
}

async function pickFolder(): Promise<string | null> {
    if (!isTauri()) return null;
    const { open } = await import('@tauri-apps/plugin-dialog');
    const picked = await open({ directory: true, multiple: false });
    return typeof picked === 'string' ? picked : null;
}

/**
 * "Todos os projetos": encontra repositórios no computador (pastas comuns ou qualquer unidade),
 * mostra o estado de cada um (branch, alterações, tarefas, perguntas) e abre a página do projeto.
 */
export default function ProjectsPanel({ projects, github, orq, onChanged, onOpen, onConnectGithub }: Props) {
    const { t } = useTranslation();
    const [path, setPath] = useState('');
    const [busy, setBusy] = useState<string | null>(null);
    const [error, setError] = useState<string | null>(null);
    const [hits, setHits] = useState<ScanHit[] | null>(null);
    const [browsing, setBrowsing] = useState(false);
    const [filter, setFilter] = useState('');
    const [repos, setRepos] = useState<Repo[] | null>(null);
    const [repoFilter, setRepoFilter] = useState('');
    const [cloneDir, setCloneDir] = useState('');

    const run = async (key: string, fn: () => Promise<void>) => {
        setBusy(key);
        setError(null);
        try {
            await fn();
        } catch (e) {
            setError(errorText(e));
        } finally {
            setBusy(null);
        }
    };

    const isKnown = (p: string) => projects.some(x => samePath(x.path, p));

    const add = (p: string) => run(`add:${p}`, async () => {
        await central('project_add', { path: p });
        setPath('');
        onChanged();
    });

    const addAll = (list: ScanHit[]) => run('add_all', async () => {
        for (const h of list.filter(h => !isKnown(h.path))) await central('project_add', { path: h.path });
        onChanged();
    });

    const browse = async () => {
        const picked = await pickFolder();
        if (picked) setPath(picked);
    };

    const scan = (root: string, depth = 2) => run('scan', async () => {
        const r = await central<{ hits: ScanHit[] }>('projects_scan', { root, depth });
        setHits(r.hits);
    });

    const discover = () => run('discover', async () => {
        const r = await central<{ hits: ScanHit[] }>('projects_discover');
        setHits(r.hits);
    });

    const loadRepos = () => run('repos', async () => {
        const r = await central<{ repos: Repo[] }>('github_repos');
        setRepos(r.repos);
    });

    const clone = (full_name: string) => run(`clone:${full_name}`, async () => {
        await central('github_clone', { full_name, parent_dir: cloneDir });
        onChanged();
    });

    const filteredRepos = (repos ?? []).filter(r => r.full_name.toLowerCase().includes(repoFilter.toLowerCase()));
    const shown = projects
        .filter(p => !filter.trim() || `${p.name} ${p.path} ${p.github_repo ?? ''}`.toLowerCase().includes(filter.toLowerCase()))
        .map(p => ({ p, s: projectStats(p, orq) }))
        .sort((a, b) => (b.s.running - a.s.running) || (b.s.questions - a.s.questions) || (Math.max(b.s.lastTaskAt, b.p.last_commit_at ?? 0) - Math.max(a.s.lastTaskAt, a.p.last_commit_at ?? 0)));
    const newHits = (hits ?? []).filter(h => !isKnown(h.path));

    return (
        <div className="p-6 space-y-6 max-w-6xl">
            <section className="space-y-3">
                <div className="flex flex-wrap items-end gap-3">
                    <div className="flex-1 min-w-64">
                        <h2 className="text-lg font-semibold text-gray-900 dark:text-white">{t('central.projects.all_title', 'Todos os projetos')}</h2>
                        <p className="text-sm text-gray-500">{t('central.projects.all_hint', 'Pastas de trabalho do seu computador e repositórios do GitHub. Abra um projeto para pedir tarefas aos agentes e acompanhar o andamento.')}</p>
                    </div>
                    <button onClick={discover} disabled={!!busy} className="btn btn-sm btn-primary">
                        {busy === 'discover' ? <Loader2 size={14} className="animate-spin" /> : <Compass size={14} />}
                        {t('central.projects.discover', 'Encontrar no computador')}
                    </button>
                    <button onClick={() => setBrowsing(b => !b)} className={`btn btn-sm ${browsing ? 'btn-active' : ''}`}>
                        <FolderTree size={14} /> {t('central.projects.browse_drives', 'Navegar pelas unidades')}
                    </button>
                </div>

                <div className="flex gap-2">
                    <input
                        value={path}
                        onChange={e => setPath(e.target.value)}
                        placeholder={t('central.projects.path_placeholder', 'Caminho da pasta, ex.: C:\\Users\\voce\\projetos\\app')}
                        className="input input-sm input-bordered flex-1"
                    />
                    {isTauri() && (
                        <button onClick={browse} className="btn btn-sm" title={t('central.projects.browse', 'Escolher pasta')}><FolderOpen size={14} /></button>
                    )}
                    <button onClick={() => add(path)} disabled={!path.trim() || !!busy} className="btn btn-sm">
                        {busy === `add:${path}` ? <Loader2 size={14} className="animate-spin" /> : <Plus size={14} />}
                        {t('central.projects.add', 'Adicionar')}
                    </button>
                    <button onClick={() => scan(path)} disabled={!path.trim() || !!busy} className="btn btn-sm" title={t('central.projects.scan_hint', 'Procura repositórios git até dois níveis abaixo da pasta')}>
                        {busy === 'scan' ? <Loader2 size={14} className="animate-spin" /> : <Search size={14} />}
                        {t('central.projects.scan', 'Procurar repositórios')}
                    </button>
                </div>

                {browsing && <FolderBrowser busy={!!busy} onAdd={p => void add(p)} onScan={(p, d) => void scan(p, d)} />}

                {error && <div className="text-sm text-red-500">{error}</div>}

                {hits && (
                    <div className="rounded-xl border border-gray-200 dark:border-base-300 bg-white dark:bg-base-100 divide-y divide-gray-200 dark:divide-base-300">
                        <div className="px-4 py-2 flex items-center gap-2 text-xs uppercase tracking-wide text-gray-500">
                            <span className="flex-1">{t('central.projects.found', 'Encontrados')} · {hits.length} · {t('central.projects.new_count', '{{count}} novos', { count: newHits.length })}</span>
                            {newHits.length > 1 && (
                                <button onClick={() => addAll(newHits)} disabled={!!busy} className="btn btn-xs normal-case">
                                    {busy === 'add_all' && <Loader2 size={12} className="animate-spin" />}
                                    {t('central.projects.add_all', 'Adicionar todos')}
                                </button>
                            )}
                            <button onClick={() => setHits(null)} className="btn btn-xs btn-ghost normal-case">{t('central.projects.close', 'Fechar')}</button>
                        </div>
                        {hits.length === 0 && <div className="px-4 py-3 text-sm text-gray-500">{t('central.projects.none_found', 'Nenhum repositório nessa pasta.')}</div>}
                        <div className="max-h-80 overflow-y-auto divide-y divide-gray-200 dark:divide-base-300">
                            {hits.map(h => (
                                <div key={h.path} className="flex items-center gap-3 px-4 py-2">
                                    <FolderGit2 size={16} className="text-gray-400" />
                                    <div className="min-w-0 flex-1">
                                        <div className="text-sm font-medium text-gray-900 dark:text-gray-100">{h.name}</div>
                                        <div className="text-xs text-gray-500 truncate">{h.path}{h.remote ? ` · ${h.remote}` : ''}</div>
                                    </div>
                                    {isKnown(h.path)
                                        ? <span className="text-xs text-gray-500">{t('central.projects.already', 'Já adicionado')}</span>
                                        : <button onClick={() => add(h.path)} disabled={!!busy} className="btn btn-xs">{t('central.projects.add', 'Adicionar')}</button>}
                                </div>
                            ))}
                        </div>
                    </div>
                )}

                {projects.length > 4 && (
                    <input value={filter} onChange={e => setFilter(e.target.value)} placeholder={t('central.projects.filter_projects', 'Filtrar projetos')} className="input input-sm input-bordered w-64" />
                )}

                <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
                    {projects.length === 0 && (
                        <div className="text-sm text-gray-500">{t('central.projects.empty', 'Nenhum projeto ainda.')}</div>
                    )}
                    {shown.map(({ p, s }) => (
                        <div
                            key={p.id}
                            role="button"
                            tabIndex={0}
                            onClick={() => onOpen(p.id)}
                            onKeyDown={e => { if (e.key === 'Enter') onOpen(p.id); }}
                            className="text-left rounded-xl border border-gray-200 dark:border-base-300 p-4 space-y-2 bg-white dark:bg-base-100 hover:border-blue-500 cursor-pointer"
                        >
                            <div className="flex items-start gap-2">
                                <FolderGit2 size={18} className="text-blue-500 mt-0.5 shrink-0" />
                                <div className="min-w-0 flex-1">
                                    <div className="font-medium text-gray-900 dark:text-white truncate">{p.name}</div>
                                    <div className="text-xs text-gray-500 truncate" title={p.path}>{p.path}</div>
                                </div>
                                <button
                                    onClick={e => { e.stopPropagation(); void run(`rm:${p.id}`, async () => { await central('project_remove', { id: p.id }); onChanged(); }); }}
                                    className="p-1 text-gray-400 hover:text-red-500"
                                    title={t('central.projects.remove', 'Tirar da Central (não apaga a pasta)')}
                                >
                                    <Trash2 size={14} />
                                </button>
                            </div>
                            {!p.exists && <div className="text-xs text-red-500">{t('central.projects.missing', 'A pasta não existe mais.')}</div>}
                            {p.exists && !p.is_git && <div className="text-xs text-gray-500">{t('central.projects.not_git', 'Pasta sem git')}</div>}
                            {p.is_git && (
                                <div className="text-xs text-gray-500 space-y-0.5">
                                    <div className="flex items-center gap-1 font-mono truncate"><GitBranch size={12} /> {p.branch} @ {p.head}</div>
                                    {p.last_commit && <div className="truncate">{p.last_commit}</div>}
                                    {p.github_repo && <div className="flex items-center gap-1"><Github size={12} /> {p.github_repo}</div>}
                                </div>
                            )}
                            <div className="flex flex-wrap gap-1.5 text-[11px]">
                                {!!p.changed_files && <span className="px-1.5 py-0.5 rounded bg-amber-100 dark:bg-amber-900/30 text-amber-700 dark:text-amber-300">{t('central.projects.changed_n', '{{count}} alterados', { count: p.changed_files })}</span>}
                                {s.running > 0 && <span className="px-1.5 py-0.5 rounded bg-blue-100 dark:bg-blue-900/30 text-blue-700 dark:text-blue-300 inline-flex items-center gap-1"><Zap size={10} /> {t('central.projects.running_n', '{{count}} rodando', { count: s.running })}</span>}
                                {s.review > 0 && <span className="px-1.5 py-0.5 rounded bg-emerald-100 dark:bg-emerald-900/30 text-emerald-700 dark:text-emerald-300">{t('central.projects.review_n', '{{count}} para revisar', { count: s.review })}</span>}
                                {s.questions > 0 && <span className="px-1.5 py-0.5 rounded bg-amber-100 dark:bg-amber-900/30 text-amber-700 dark:text-amber-300 inline-flex items-center gap-1"><MessageCircleQuestion size={10} /> {t('central.projects.questions_n', '{{count}} perguntas', { count: s.questions })}</span>}
                                {s.open === 0 && p.is_git && <span className="px-1.5 py-0.5 rounded bg-gray-100 dark:bg-base-200 text-gray-500">{t('central.projects.idle', 'sem tarefas abertas')}</span>}
                            </div>
                        </div>
                    ))}
                </div>
            </section>

            <section className="space-y-3">
                <h2 className="text-lg font-semibold text-gray-900 dark:text-white flex items-center gap-2"><Github size={18} /> {t('central.projects.github_title', 'Do GitHub')}</h2>
                {!github.connected ? (
                    <div className="text-sm text-gray-500">
                        {t('central.projects.github_connect', 'Conecte o GitHub para listar e clonar seus repositórios.')}{' '}
                        <button onClick={onConnectGithub} className="link link-primary">{t('central.projects.github_connect_btn', 'Conectar')}</button>
                    </div>
                ) : (
                    <>
                        <div className="flex gap-2">
                            <button onClick={loadRepos} disabled={!!busy} className="btn btn-sm">
                                {busy === 'repos' && <Loader2 size={14} className="animate-spin" />}
                                {repos ? t('central.projects.reload_repos', 'Atualizar lista') : t('central.projects.load_repos', 'Listar meus repositórios')}
                            </button>
                            {repos && (
                                <input value={repoFilter} onChange={e => setRepoFilter(e.target.value)} placeholder={t('central.projects.filter', 'Filtrar')} className="input input-sm input-bordered w-48" />
                            )}
                            {repos && (
                                <input value={cloneDir} onChange={e => setCloneDir(e.target.value)} placeholder={t('central.projects.clone_dir', 'Pasta onde clonar')} className="input input-sm input-bordered flex-1" />
                            )}
                        </div>
                        {repos && (
                            <div className="rounded-xl border border-gray-200 dark:border-base-300 divide-y divide-gray-200 dark:divide-base-300 max-h-[420px] overflow-y-auto">
                                {filteredRepos.map(r => {
                                    const local = projects.find(p => p.github_repo?.toLowerCase() === r.full_name.toLowerCase());
                                    return (
                                        <div key={r.full_name} className="flex items-center gap-3 px-4 py-2">
                                            <div className="min-w-0 flex-1">
                                                <div className="text-sm font-medium text-gray-900 dark:text-gray-100">
                                                    {r.full_name} {r.private && <span className="ml-1 text-[10px] uppercase text-gray-500 border border-gray-300 dark:border-base-300 rounded px-1">{t('central.projects.private', 'privado')}</span>}
                                                </div>
                                                {r.description && <div className="text-xs text-gray-500 truncate">{r.description}</div>}
                                            </div>
                                            {local
                                                ? <span className="text-xs text-gray-500">{t('central.projects.local', 'Já está na Central')}</span>
                                                : (
                                                    <button onClick={() => clone(r.full_name)} disabled={!cloneDir.trim() || !!busy} className="btn btn-xs" title={!cloneDir.trim() ? t('central.projects.clone_dir_first', 'Informe a pasta onde clonar') : ''}>
                                                        {busy === `clone:${r.full_name}` && <Loader2 size={12} className="animate-spin" />}
                                                        {t('central.projects.clone', 'Clonar')}
                                                    </button>
                                                )}
                                        </div>
                                    );
                                })}
                            </div>
                        )}
                    </>
                )}
            </section>
        </div>
    );
}
