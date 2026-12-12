import { useCallback, useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useNavigate, useSearchParams } from 'react-router-dom';
import { Activity, ArrowUp, Bot, FolderGit2, Github, Home, Link2, MessageSquare, Network, Plus, Search, Smartphone, Users, Wand2, Workflow } from 'lucide-react';
import { useProxyModels } from '../hooks/useProxyModels';
import ChatPanel from './central/ChatPanel';
import ProjectsPanel from './central/ProjectsPanel';
import ConnectionsPanel from './central/ConnectionsPanel';
import NotificationsPanel from './central/NotificationsPanel';
import AgentPanel from './central/AgentPanel';
import ProjectPage from './central/ProjectPage';
import { useOrchestration } from './central/orq';
import { central, Conversation, errorText, formatTokens, Overview, timeAgo } from './central/api';
import { CENTRAL_TOOLS, CentralTool, isToolAvailable } from './central/modules';

type View = 'home' | 'chat' | 'agent' | 'projects' | 'project' | 'connections' | 'notify';

const TOOL_ICONS: Record<CentralTool['icon'], typeof Bot> = {
    bot: Bot, workflow: Workflow, wand: Wand2, users: Users, network: Network, activity: Activity,
};

const EMPTY: Overview = {
    github: { connected: false, scopes: [], device_scopes: '' },
    projects: [],
    conversations: [],
    gateway_running: false,
};

function pickDefaultModel(ids: string[]): string {
    const prefer = ['claude-sonnet', 'claude-opus', 'gemini-3-pro', 'gemini-2.5-pro', 'gemini'];
    for (const p of prefer) {
        const hit = ids.find(id => id.toLowerCase().includes(p));
        if (hit) return hit;
    }
    return ids[0] ?? '';
}

/**
 * Central: um lugar só para projetos, conversas com os modelos, conexões
 * (GitHub e serviços) e atalhos para as ferramentas de agentes.
 */
export default function Central() {
    const { t } = useTranslation();
    const navigate = useNavigate();
    const [params, setParams] = useSearchParams();
    const { models } = useProxyModels();
    const [overview, setOverview] = useState<Overview>(EMPTY);
    const [loadError, setLoadError] = useState<string | null>(null);
    const [draft, setDraft] = useState<{ text: string; projectId: string | null; model: string } | null>(null);
    const [homeText, setHomeText] = useState('');
    const [homeProject, setHomeProject] = useState<string>('');
    const [homeMode, setHomeMode] = useState<'chat' | 'agent'>(() => (localStorage.getItem('central_home_mode') === 'agent' ? 'agent' : 'chat'));
    const [agentDraft, setAgentDraft] = useState<{ text: string; projectId: string | null } | null>(null);

    const view = (params.get('v') as View) || 'home';
    const conversationId = params.get('c');
    const openProjectId = params.get('p');
    const orq = useOrchestration();
    const setView = (v: View, c?: string | null) => {
        const next: Record<string, string> = { v };
        if (c) next[v === 'project' ? 'p' : 'c'] = c;
        setParams(next);
    };
    const openProject = overview.projects.find(p => p.id === openProjectId);

    const modelList = useMemo(() => models.map(m => ({ id: m.id, name: m.name })), [models]);
    const defaultModel = useMemo(() => pickDefaultModel(modelList.map(m => m.id)), [modelList]);

    const refresh = useCallback(async () => {
        try {
            setOverview(await central<Overview>('overview'));
            setLoadError(null);
        } catch (e) {
            setLoadError(errorText(e));
        }
    }, []);

    useEffect(() => { void refresh(); }, [refresh]);

    const startFromHome = (text: string, projectId: string | null) => {
        if (!text.trim()) return;
        if (homeMode === 'agent') {
            setAgentDraft({ text: text.trim(), projectId });
            setHomeText('');
            setView(projectId ? 'project' : 'agent', projectId);
            return;
        }
        setDraft({ text: text.trim(), projectId, model: defaultModel });
        setHomeText('');
        setView('chat');
    };

    const onConversationChanged = (conv: Conversation | null) => {
        void refresh();
        if (!conv) setView('chat');
        else if (conv.id !== conversationId) setParams({ v: 'chat', c: conv.id }, { replace: true });
    };

    const nav = [
        { id: 'home' as View, label: t('central.nav.home', 'Início'), icon: Home },
        { id: 'projects' as View, label: t('central.nav.all_projects', 'Todos os projetos'), hint: t('central.nav.projects_hint', 'Pastas e repositórios'), icon: FolderGit2 },
        { id: 'agent' as View, label: t('central.nav.agent', 'Agentes trabalhando'), hint: t('central.nav.agent_hint', 'Pedidos que mudam o código'), icon: Bot },
        { id: 'chat' as View, label: t('central.nav.chat', 'Conversas'), hint: t('central.nav.chat_hint', 'Pedidos aos modelos'), icon: MessageSquare },
        { id: 'connections' as View, label: t('central.nav.connections', 'Conexões'), hint: t('central.nav.connections_hint', 'GitHub e serviços'), icon: Link2 },
        { id: 'notify' as View, label: t('central.nav.notify', 'Avisos no celular'), hint: t('central.nav.notify_hint', 'Telegram ou ntfy'), icon: Smartphone },
    ];

    return (
        <div className="h-full flex min-h-0 bg-gray-50 dark:bg-base-300">
            <aside className="w-64 shrink-0 border-r border-gray-200 dark:border-base-300 bg-white dark:bg-base-100 flex flex-col min-h-0">
                <nav className="p-2 space-y-0.5">
                    {nav.map(n => (
                        <button
                            key={n.id}
                            onClick={() => setView(n.id)}
                            className={`w-full flex items-start gap-3 rounded-lg px-3 py-2 text-left ${view === n.id || (view === 'project' && n.id === 'projects') ? 'bg-blue-50 dark:bg-base-200 text-blue-600 dark:text-white' : 'text-gray-700 dark:text-gray-300 hover:bg-gray-100 dark:hover:bg-base-200'}`}
                        >
                            <n.icon size={16} className="mt-0.5 shrink-0" />
                            <span className="min-w-0">
                                <span className="block text-sm font-medium">{n.label}</span>
                                {n.hint && <span className="block text-xs text-gray-500">{n.hint}</span>}
                            </span>
                        </button>
                    ))}
                </nav>

                <button
                    onClick={() => window.dispatchEvent(new Event('open-command-palette'))}
                    className="mx-2 mt-1 flex items-center gap-2 rounded-lg border border-gray-200 dark:border-base-300 px-3 py-1.5 text-xs text-gray-500 hover:border-blue-500"
                >
                    <Search size={12} /> <span className="flex-1 text-left">{t('palette.open', 'Buscar')}</span>
                    <kbd className="text-[10px] border border-gray-300 dark:border-base-300 rounded px-1">Ctrl K</kbd>
                </button>
                <div className="px-4 pt-3 pb-1 flex items-center justify-between text-xs uppercase tracking-wide text-gray-500">
                    {t('central.recent', 'Recentes')}
                    <button onClick={() => setView('chat')} title={t('central.chat.new', 'Nova conversa')} className="p-1 hover:text-blue-500"><Plus size={14} /></button>
                </div>
                <div className="flex-1 min-h-0 overflow-y-auto px-2 pb-2 space-y-0.5">
                    {overview.conversations.length === 0 && <div className="px-3 py-2 text-xs text-gray-500">{t('central.no_conversations', 'Nenhuma conversa ainda.')}</div>}
                    {overview.conversations.map(c => (
                        <button
                            key={c.id}
                            onClick={() => setView('chat', c.id)}
                            className={`w-full text-left rounded-lg px-3 py-2 ${conversationId === c.id && view === 'chat' ? 'bg-gray-100 dark:bg-base-200' : 'hover:bg-gray-100 dark:hover:bg-base-200'}`}
                        >
                            <div className="flex items-center gap-2">
                                <span className="flex-1 truncate text-sm text-gray-900 dark:text-gray-100">{c.title}</span>
                                <span className="text-[11px] text-gray-500">{timeAgo(c.updated_at)}</span>
                            </div>
                            <div className="text-[11px] text-gray-500 truncate">
                                {overview.projects.find(p => p.id === c.project_id)?.name ?? t('central.chat.no_project', 'Sem projeto')} · {formatTokens(c.total_tokens)} tok
                            </div>
                        </button>
                    ))}
                </div>

                <div className="border-t border-gray-200 dark:border-base-300 p-2">
                    <div className="px-2 pb-1 text-xs uppercase tracking-wide text-gray-500">{t('central.tools.title', 'Ferramentas')}</div>
                    {CENTRAL_TOOLS.filter(isToolAvailable).map(tool => {
                        const Icon = TOOL_ICONS[tool.icon];
                        return (
                            <button key={tool.id} onClick={() => navigate(tool.route)} className="w-full flex items-center gap-2 rounded-md px-2 py-1.5 text-sm text-gray-700 dark:text-gray-300 hover:bg-gray-100 dark:hover:bg-base-200">
                                <Icon size={14} /> {t(`central.tools.${tool.id}`, tool.id)}
                            </button>
                        );
                    })}
                </div>
            </aside>

            <main className="flex-1 min-w-0 min-h-0 overflow-y-auto">
                {loadError && <div className="m-4 rounded-lg border border-red-300 dark:border-red-900 p-3 text-sm text-red-500">{loadError}</div>}

                {view === 'home' && (
                    <div className="max-w-3xl mx-auto px-6 py-10 space-y-8">
                        <div className="text-center space-y-2">
                            <h1 className="text-2xl font-semibold text-gray-900 dark:text-white">{t('central.home.title', 'Qual é o próximo pedido?')}</h1>
                            <p className="text-sm text-gray-500">{t('central.home.subtitle', 'Escreva o que precisa. Escolha um projeto para o modelo trabalhar com o contexto dele.')}</p>
                        </div>

                        <div className="rounded-2xl border border-gray-200 dark:border-base-300 bg-white dark:bg-base-100 focus-within:border-blue-500">
                            <textarea
                                value={homeText}
                                onChange={e => setHomeText(e.target.value)}
                                onKeyDown={e => {
                                    if (e.key === 'Enter' && !e.shiftKey) {
                                        e.preventDefault();
                                        startFromHome(homeText, homeProject || null);
                                    }
                                }}
                                rows={4}
                                placeholder={t('central.home.placeholder', 'Ex.: revise o fluxo de login e diga o que está faltando')}
                                className="w-full resize-none bg-transparent px-4 pt-4 text-sm outline-none text-gray-900 dark:text-gray-100"
                            />
                            <div className="flex items-center gap-2 px-3 pb-3">
                                <div className="inline-flex p-0.5 rounded-full bg-gray-100 dark:bg-base-200 text-xs" role="tablist">
                                    {(['chat', 'agent'] as const).map(m => (
                                        <button
                                            key={m}
                                            role="tab"
                                            aria-selected={homeMode === m}
                                            onClick={() => { setHomeMode(m); localStorage.setItem('central_home_mode', m); }}
                                            className={`px-3 py-1 rounded-full whitespace-nowrap ${homeMode === m ? 'bg-white dark:bg-base-100 text-gray-900 dark:text-white shadow-sm' : 'text-gray-500'}`}
                                        >
                                            {m === 'chat' ? t('central.home.mode_chat', 'Conversar') : t('central.home.mode_agent', 'Pedir ao agente')}
                                        </button>
                                    ))}
                                </div>
                                <select value={homeProject} onChange={e => setHomeProject(e.target.value)} className="select select-sm select-bordered max-w-[260px]">
                                    <option value="">{t('central.chat.no_project', 'Sem projeto')}</option>
                                    {overview.projects.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
                                </select>
                                {homeMode === 'chat' ? (
                                    <span className="text-xs text-gray-500 font-mono truncate">{defaultModel || t('central.home.no_model', 'nenhum modelo disponível')}</span>
                                ) : (
                                    <span className="text-xs text-gray-500 truncate">{t('central.home.agent_hint', 'Claude Code ou Codex, numa worktree')}</span>
                                )}
                                <div className="flex-1" />
                                <button
                                    onClick={() => startFromHome(homeText, homeProject || null)}
                                    disabled={!homeText.trim()}
                                    className="h-9 w-9 rounded-full bg-blue-600 text-white flex items-center justify-center disabled:opacity-40"
                                    aria-label={t('central.chat.send', 'Enviar')}
                                >
                                    <ArrowUp size={16} />
                                </button>
                            </div>
                        </div>
                        {homeMode === 'chat' && !overview.gateway_running && (
                            <div className="text-xs text-amber-600 dark:text-amber-400 text-center">
                                {t('central.home.gateway_off', 'O proxy está parado: as conversas só funcionam com ele em execução.')}{' '}
                                <button className="link" onClick={() => navigate('/api-proxy')}>{t('central.home.open_proxy', 'Abrir Proxy da API')}</button>
                            </div>
                        )}

                        <div className="grid gap-3 md:grid-cols-3">
                            <button onClick={() => setView('projects')} className="text-left rounded-xl border border-gray-200 dark:border-base-300 bg-white dark:bg-base-100 p-4 hover:border-blue-500">
                                <FolderGit2 size={18} className="text-blue-500 mb-2" />
                                <div className="text-sm font-medium text-gray-900 dark:text-white">{t('central.home.card_project', 'Abrir um projeto')}</div>
                                <div className="text-xs text-gray-500 mt-1">{overview.projects.length} {t('central.home.card_project_desc', 'na Central · adicione uma pasta ou clone do GitHub')}</div>
                            </button>
                            <button onClick={() => setView('connections')} className="text-left rounded-xl border border-gray-200 dark:border-base-300 bg-white dark:bg-base-100 p-4 hover:border-blue-500">
                                <Github size={18} className="text-blue-500 mb-2" />
                                <div className="text-sm font-medium text-gray-900 dark:text-white">
                                    {overview.github.connected ? `@${overview.github.login}` : t('central.home.card_github', 'Conectar o GitHub')}
                                </div>
                                <div className="text-xs text-gray-500 mt-1">
                                    {overview.github.connected ? t('central.home.card_github_ok', 'GitHub conectado') : t('central.home.card_github_desc', 'Navegador, gh CLI ou token')}
                                </div>
                            </button>
                            <button onClick={() => setView('chat')} className="text-left rounded-xl border border-gray-200 dark:border-base-300 bg-white dark:bg-base-100 p-4 hover:border-blue-500">
                                <MessageSquare size={18} className="text-blue-500 mb-2" />
                                <div className="text-sm font-medium text-gray-900 dark:text-white">{t('central.home.card_chat', 'Conversa solta')}</div>
                                <div className="text-xs text-gray-500 mt-1">{t('central.home.card_chat_desc', 'Uma pergunta rápida, sem projeto')}</div>
                            </button>
                        </div>

                        <div className="space-y-2">
                            <div className="text-xs uppercase tracking-wide text-gray-500">{t('central.tools.title', 'Ferramentas')}</div>
                            <div className="grid gap-2 md:grid-cols-3">
                                {CENTRAL_TOOLS.map(tool => {
                                    const Icon = TOOL_ICONS[tool.icon];
                                    const available = isToolAvailable(tool);
                                    return (
                                        <button
                                            key={tool.id}
                                            disabled={!available}
                                            onClick={() => navigate(tool.route)}
                                            className="flex items-start gap-3 text-left rounded-lg border border-gray-200 dark:border-base-300 bg-white dark:bg-base-100 p-3 hover:border-blue-500 disabled:opacity-50 disabled:hover:border-gray-200"
                                        >
                                            <Icon size={16} className="mt-0.5 text-gray-500" />
                                            <span>
                                                <span className="block text-sm text-gray-900 dark:text-white">{t(`central.tools.${tool.id}`, tool.id)}</span>
                                                <span className="block text-xs text-gray-500">
                                                    {available ? t(`central.tools.${tool.id}_desc`, '') : t('central.tools.after_pr', 'Disponível quando a PR #{{pr}} for mesclada', { pr: tool.pr })}
                                                </span>
                                            </span>
                                        </button>
                                    );
                                })}
                            </div>
                        </div>
                    </div>
                )}

                {view === 'chat' && (
                    <ChatPanel
                        conversationId={conversationId}
                        draft={conversationId ? null : draft}
                        projects={overview.projects}
                        models={modelList}
                        defaultModel={defaultModel}
                        onChanged={onConversationChanged}
                    />
                )}

                {view === 'agent' && (
                    <AgentPanel projects={overview.projects} orq={orq} draft={agentDraft} onOpenProjects={() => setView('projects')} />
                )}

                {view === 'projects' && (
                    <ProjectsPanel
                        projects={overview.projects}
                        github={overview.github}
                        onChanged={refresh}
                        orq={orq}
                        onOpen={projectId => setView('project', projectId)}
                        onConnectGithub={() => setView('connections')}
                    />
                )}

                {view === 'project' && openProject && (
                    <ProjectPage
                        key={openProject.id}
                        project={openProject}
                        projects={overview.projects}
                        conversations={overview.conversations}
                        orq={orq}
                        draft={agentDraft?.projectId === openProject.id ? agentDraft : null}
                        onBack={() => setView('projects')}
                        onOpenChat={id => setView('chat', id)}
                        onNewChat={projectId => { setDraft({ text: '', projectId, model: defaultModel }); setView('chat'); }}
                    />
                )}
                {view === 'project' && !openProject && overview.projects.length > 0 && (
                    <div className="p-6 text-sm text-gray-500">{t('central.project.not_found', 'Projeto não encontrado.')}</div>
                )}

                {view === 'connections' && <ConnectionsPanel github={overview.github} onChanged={refresh} />}
                {view === 'notify' && <NotificationsPanel />}
            </main>
        </div>
    );
}
