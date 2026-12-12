import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { FolderOpen, FolderGit2, GitBranch, Github, Loader2, MessageSquarePlus, Plus, Search, Trash2 } from 'lucide-react';
import { isTauri } from '../../utils/env';
import { central, errorText, GithubView, ProjectView, Repo, ScanHit } from './api';

interface Props {
    projects: ProjectView[];
    github: GithubView;
    onChanged: () => void;
    onAsk: (projectId: string) => void;
    onConnectGithub: () => void;
}

async function pickFolder(): Promise<string | null> {
    if (!isTauri()) return null;
    const { open } = await import('@tauri-apps/plugin-dialog');
    const picked = await open({ directory: true, multiple: false });
    return typeof picked === 'string' ? picked : null;
}

export default function ProjectsPanel({ projects, github, onChanged, onAsk, onConnectGithub }: Props) {
    const { t } = useTranslation();
    const [path, setPath] = useState('');
    const [busy, setBusy] = useState<string | null>(null);
    const [error, setError] = useState<string | null>(null);
    const [hits, setHits] = useState<ScanHit[] | null>(null);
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

    const add = (p: string) => run('add', async () => {
        await central('project_add', { path: p });
        setPath('');
        onChanged();
    });

    const browse = async () => {
        const picked = await pickFolder();
        if (picked) setPath(picked);
    };

    const scan = () => run('scan', async () => {
        const r = await central<{ hits: ScanHit[] }>('projects_scan', { root: path });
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

    const known = new Set(projects.map(p => p.path));
    const filteredRepos = (repos ?? []).filter(r => r.full_name.toLowerCase().includes(repoFilter.toLowerCase()));

    return (
        <div className="p-6 space-y-6 max-w-5xl">
            <section className="space-y-3">
                <h2 className="text-lg font-semibold text-gray-900 dark:text-white">{t('central.projects.title', 'Projetos de código')}</h2>
                <p className="text-sm text-gray-500">{t('central.projects.hint', 'Uma pasta do seu computador, normalmente um repositório git. As conversas abertas num projeto recebem o contexto dele.')}</p>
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
                    <button onClick={() => add(path)} disabled={!path.trim() || !!busy} className="btn btn-sm btn-primary">
                        {busy === 'add' ? <Loader2 size={14} className="animate-spin" /> : <Plus size={14} />}
                        {t('central.projects.add', 'Adicionar')}
                    </button>
                    <button onClick={scan} disabled={!path.trim() || !!busy} className="btn btn-sm" title={t('central.projects.scan_hint', 'Procura repositórios git até dois níveis abaixo da pasta')}>
                        {busy === 'scan' ? <Loader2 size={14} className="animate-spin" /> : <Search size={14} />}
                        {t('central.projects.scan', 'Procurar repositórios')}
                    </button>
                </div>
                {error && <div className="text-sm text-red-500">{error}</div>}

                {hits && (
                    <div className="rounded-xl border border-gray-200 dark:border-base-300 divide-y divide-gray-200 dark:divide-base-300">
                        <div className="px-4 py-2 text-xs uppercase tracking-wide text-gray-500">
                            {t('central.projects.found', 'Encontrados')} · {hits.length}
                        </div>
                        {hits.length === 0 && <div className="px-4 py-3 text-sm text-gray-500">{t('central.projects.none_found', 'Nenhum repositório nessa pasta.')}</div>}
                        {hits.map(h => (
                            <div key={h.path} className="flex items-center gap-3 px-4 py-2">
                                <FolderGit2 size={16} className="text-gray-400" />
                                <div className="min-w-0 flex-1">
                                    <div className="text-sm font-medium text-gray-900 dark:text-gray-100">{h.name}</div>
                                    <div className="text-xs text-gray-500 truncate">{h.path}</div>
                                </div>
                                {known.has(h.path)
                                    ? <span className="text-xs text-gray-500">{t('central.projects.already', 'Já adicionado')}</span>
                                    : <button onClick={() => add(h.path)} className="btn btn-xs">{t('central.projects.add', 'Adicionar')}</button>}
                            </div>
                        ))}
                    </div>
                )}

                <div className="grid gap-3 md:grid-cols-2">
                    {projects.length === 0 && (
                        <div className="text-sm text-gray-500">{t('central.projects.empty', 'Nenhum projeto ainda.')}</div>
                    )}
                    {projects.map(p => (
                        <div key={p.id} className="rounded-xl border border-gray-200 dark:border-base-300 p-4 space-y-2 bg-white dark:bg-base-100">
                            <div className="flex items-start gap-2">
                                <FolderGit2 size={18} className="text-blue-500 mt-0.5" />
                                <div className="min-w-0 flex-1">
                                    <div className="font-medium text-gray-900 dark:text-white">{p.name}</div>
                                    <div className="text-xs text-gray-500 truncate" title={p.path}>{p.path}</div>
                                </div>
                                <button
                                    onClick={() => run(`rm:${p.id}`, async () => { await central('project_remove', { id: p.id }); onChanged(); })}
                                    className="p-1 text-gray-400 hover:text-red-500"
                                    title={t('central.projects.remove', 'Tirar da Central (não apaga a pasta)')}
                                >
                                    <Trash2 size={14} />
                                </button>
                            </div>
                            {!p.exists && <div className="text-xs text-red-500">{t('central.projects.missing', 'A pasta não existe mais.')}</div>}
                            {p.is_git && (
                                <div className="text-xs text-gray-500 space-y-0.5">
                                    <div className="flex items-center gap-1 font-mono"><GitBranch size={12} /> {p.branch} @ {p.head}</div>
                                    {p.last_commit && <div className="truncate">{p.last_commit}</div>}
                                    {!!p.changed_files && <div>{p.changed_files} {t('central.projects.changed', 'arquivos alterados')}</div>}
                                    {p.github_repo && <div className="flex items-center gap-1"><Github size={12} /> {p.github_repo}</div>}
                                </div>
                            )}
                            <button onClick={() => onAsk(p.id)} className="btn btn-xs">
                                <MessageSquarePlus size={12} /> {t('central.projects.ask', 'Pedir ao agente neste projeto')}
                            </button>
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
