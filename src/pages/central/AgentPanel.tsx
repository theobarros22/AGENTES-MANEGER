import { useCallback, useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useNavigate } from 'react-router-dom';
import { Bot, ExternalLink, GitBranch, Loader2, Play } from 'lucide-react';
import { ACTIVE, call, NextAction, Project as OrqProject, short, STAGE_STYLE, TaskView } from '../orchestration/shared';
import { errorText, ProjectView } from './api';
import { samePath, titleFrom } from './agentTask';

type Provider = 'claude' | 'codex';

interface Props {
    projects: ProjectView[];
    draft?: { text: string; projectId: string | null } | null;
    onOpenProjects: () => void;
}

const ACTOR = 'central';
const DEFAULT_MODEL: Record<Provider, string> = { claude: 'sonnet', codex: '' };

function DiffView({ diff }: { diff: string }) {
    return (
        <pre className="text-[11px] leading-relaxed bg-gray-50 dark:bg-base-300 p-3 rounded-lg max-h-96 overflow-auto">
            {diff.split('\n').map((line, i) => (
                <div
                    key={i}
                    className={
                        line.startsWith('+') && !line.startsWith('+++')
                            ? 'text-emerald-700 dark:text-emerald-400'
                            : line.startsWith('-') && !line.startsWith('---')
                                ? 'text-red-700 dark:text-red-400'
                                : 'text-gray-600 dark:text-gray-400'
                    }
                >
                    {line || ' '}
                </div>
            ))}
        </pre>
    );
}

/**
 * Pedidos aos agentes nativos (Claude Code / Codex) a partir da Central. Cada pedido vira uma
 * tarefa do piloto de orquestração: worktree própria, commit feito pelo supervisor, teste no
 * checkout limpo do SHA entregue e aprovação presa a esse SHA.
 */
export default function AgentPanel({ projects, draft, onOpenProjects }: Props) {
    const { t } = useTranslation();
    const navigate = useNavigate();
    const gitProjects = projects.filter(p => p.is_git && p.exists);

    const [orqProjects, setOrqProjects] = useState<OrqProject[]>([]);
    const [tasks, setTasks] = useState<TaskView[]>([]);
    const [selectedId, setSelectedId] = useState<string | null>(null);
    const [detail, setDetail] = useState<TaskView | null>(null);
    const [error, setError] = useState<string | null>(null);
    const [busy, setBusy] = useState(false);

    const [projectId, setProjectId] = useState('');
    const [provider, setProvider] = useState<Provider>(() => (localStorage.getItem('central_agent_provider') as Provider) || 'claude');
    const [model, setModel] = useState(() => localStorage.getItem(`central_agent_model_${provider}`) ?? DEFAULT_MODEL[provider]);
    const [brief, setBrief] = useState('');
    const [verify, setVerify] = useState('');

    useEffect(() => {
        if (draft) {
            setBrief(draft.text);
            if (draft.projectId) setProjectId(draft.projectId);
        }
    }, [draft]);

    useEffect(() => {
        if (!projectId && gitProjects[0]) setProjectId(gitProjects[0].id);
    }, [gitProjects, projectId]);

    const chooseProvider = (p: Provider) => {
        setProvider(p);
        localStorage.setItem('central_agent_provider', p);
        setModel(localStorage.getItem(`central_agent_model_${p}`) ?? DEFAULT_MODEL[p]);
    };

    const selected = gitProjects.find(p => p.id === projectId);
    const orqProject = useMemo(
        () => (selected ? orqProjects.find(o => samePath(o.repoRoot, selected.path)) : undefined),
        [orqProjects, selected],
    );

    const centralTasks = useMemo(() => {
        const roots = orqProjects.filter(o => projects.some(p => samePath(o.repoRoot, p.path))).map(o => o.id);
        return tasks
            .filter(task => roots.includes(task.projectId) || task.executor.startsWith('native:'))
            .filter(task => !task.comparisonId)
            .slice()
            .reverse();
    }, [tasks, orqProjects, projects]);

    const refresh = useCallback(async () => {
        try {
            const list = await call<{ projects: OrqProject[]; tasks: TaskView[] }>({ action: 'list' });
            setOrqProjects(list.projects);
            setTasks(list.tasks);
            if (selectedId) setDetail(await call<TaskView>({ action: 'get_task', taskId: selectedId }));
        } catch (e) {
            setError(errorText(e));
        }
    }, [selectedId]);

    useEffect(() => { void refresh(); }, [refresh]);

    const anyActive = tasks.some(task => ACTIVE.includes(task.stage));
    useEffect(() => {
        if (!anyActive) return;
        const timer = setInterval(refresh, 2000);
        return () => clearInterval(timer);
    }, [anyActive, refresh]);

    const submit = async () => {
        if (!selected || !brief.trim() || !model.trim() || busy) return;
        setBusy(true);
        setError(null);
        try {
            let orqId = orqProject?.id;
            if (!orqId) {
                if (!verify.trim()) throw new Error(t('central.agent.verify_required', 'Informe o comando que testa este projeto.'));
                const created = await call<OrqProject>({
                    action: 'create_project',
                    name: selected.name,
                    repoPath: selected.path,
                    baseRef: 'HEAD',
                    verifyCommand: verify.trim(),
                    executorCommand: '',
                });
                orqId = created.id;
            }
            localStorage.setItem(`central_agent_model_${provider}`, model.trim());
            const task = await call<TaskView>({
                action: 'create_task',
                projectId: orqId,
                title: titleFrom(brief),
                brief: brief.trim(),
                executorCommand: `native:${provider}:${model.trim()}`,
                actor: ACTOR,
            });
            await call({ action: 'start', taskId: task.id, actor: ACTOR });
            setBrief('');
            setSelectedId(task.id);
        } catch (e) {
            setError(errorText(e));
        } finally {
            setBusy(false);
            void refresh();
        }
    };

    const act = async (task: TaskView, a: NextAction) => {
        setBusy(true);
        setError(null);
        const base = { taskId: task.id, actor: ACTOR };
        try {
            if (a.action === 'decide') await call({ ...base, action: 'decide', choice: a.choice, sha: a.sha });
            else if (a.action === 'integrate') await call({ ...base, action: 'integrate', sha: a.sha });
            else if (a.action === 'retry') await call({ ...base, action: 'retry', attempt: a.attempt });
            else await call({ ...base, action: a.action });
        } catch (e) {
            setError(errorText(e));
        } finally {
            setBusy(false);
            void refresh();
        }
    };

    const delivery = detail?.currentDelivery;
    const check = delivery?.check;
    const actions = (detail?.nextActions ?? []).filter(a => a.action !== 'deliver' && a.action !== 'pick_winner');

    return (
        <div className="p-6 space-y-6 max-w-6xl">
            <section className="rounded-xl border border-gray-200 dark:border-base-300 bg-white dark:bg-base-100 p-5 space-y-4">
                <div>
                    <h2 className="text-lg font-semibold text-gray-900 dark:text-white flex items-center gap-2"><Bot size={18} /> {t('central.agent.title', 'Pedir ao agente')}</h2>
                    <p className="text-sm text-gray-500 mt-1">
                        {t('central.agent.hint', 'O agente trabalha numa cópia separada do projeto (worktree). Quando ele termina, o app faz o commit, roda o teste do projeto num checkout limpo e mostra o diff para você aprovar.')}
                    </p>
                </div>

                {gitProjects.length === 0 ? (
                    <div className="text-sm text-gray-500">
                        {t('central.agent.no_projects', 'Adicione um projeto git primeiro.')}{' '}
                        <button className="link link-primary" onClick={onOpenProjects}>{t('central.nav.projects', 'Projetos de código')}</button>
                    </div>
                ) : (
                    <>
                        <div className="grid gap-3 md:grid-cols-3">
                            <label className="space-y-1">
                                <span className="text-xs text-gray-500">{t('central.agent.project', 'Projeto')}</span>
                                <select value={projectId} onChange={e => setProjectId(e.target.value)} className="select select-sm select-bordered w-full">
                                    {gitProjects.map(p => <option key={p.id} value={p.id}>{p.name}{p.branch ? ` · ${p.branch}` : ''}</option>)}
                                </select>
                            </label>
                            <label className="space-y-1">
                                <span className="text-xs text-gray-500">{t('central.agent.service', 'Agente')}</span>
                                <select value={provider} onChange={e => chooseProvider(e.target.value as Provider)} className="select select-sm select-bordered w-full">
                                    <option value="claude">Claude Code</option>
                                    <option value="codex">Codex</option>
                                </select>
                            </label>
                            <label className="space-y-1">
                                <span className="text-xs text-gray-500">{t('central.agent.model', 'Modelo da sua assinatura')}</span>
                                <input value={model} onChange={e => setModel(e.target.value)} spellCheck={false} placeholder={provider === 'claude' ? 'sonnet' : 'gpt-5-codex'} className="input input-sm input-bordered w-full font-mono" />
                            </label>
                        </div>
                        {selected && !orqProject && (
                            <label className="block space-y-1">
                                <span className="text-xs text-gray-500">{t('central.agent.verify', 'Comando de teste do projeto (roda no checkout limpo de cada entrega)')}</span>
                                <input value={verify} onChange={e => setVerify(e.target.value)} spellCheck={false} placeholder="npm test" className="input input-sm input-bordered w-full font-mono" />
                            </label>
                        )}
                        {orqProject && (
                            <div className="text-xs text-gray-500">
                                {t('central.agent.verify_existing', 'Teste do projeto')}: <code className="font-mono">{orqProject.verifyCommand}</code>
                            </div>
                        )}
                        <textarea
                            value={brief}
                            onChange={e => setBrief(e.target.value)}
                            rows={4}
                            placeholder={t('central.agent.placeholder', 'Descreva a mudança. Ex.: adicione validação de e-mail no formulário de cadastro e um teste para ela.')}
                            className="textarea textarea-bordered w-full text-sm"
                        />
                        {error && <div className="text-sm text-red-500">{error}</div>}
                        <div className="flex items-center gap-3">
                            <button onClick={submit} disabled={busy || !brief.trim() || !model.trim() || (!orqProject && !verify.trim())} className="btn btn-sm btn-primary">
                                {busy ? <Loader2 size={14} className="animate-spin" /> : <Play size={14} />} {t('central.agent.submit', 'Enviar ao agente')}
                            </button>
                            <span className="text-xs text-gray-500">
                                {t('central.agent.account_note', 'Usa a conta ativa do serviço na página Agentes. Se o limite da assinatura acabar, a tarefa para; ela não passa para outra conta.')}
                            </span>
                        </div>
                    </>
                )}
            </section>

            <section className="grid gap-4 lg:grid-cols-[320px_1fr]">
                <div className="space-y-1">
                    <div className="text-xs uppercase tracking-wide text-gray-500 px-1 pb-1">{t('central.agent.tasks', 'Tarefas')}</div>
                    {centralTasks.length === 0 && <div className="text-sm text-gray-500 px-1">{t('central.agent.no_tasks', 'Nenhuma tarefa ainda.')}</div>}
                    {centralTasks.map(task => (
                        <button
                            key={task.id}
                            onClick={() => setSelectedId(task.id)}
                            className={`w-full text-left rounded-lg border px-3 py-2 ${selectedId === task.id ? 'border-blue-500 bg-white dark:bg-base-100' : 'border-gray-200 dark:border-base-300 hover:bg-white dark:hover:bg-base-100'}`}
                        >
                            <div className="flex items-center gap-2">
                                <span className="flex-1 truncate text-sm text-gray-900 dark:text-gray-100">{task.title}</span>
                                <span className={`text-[10px] px-1.5 py-0.5 rounded ${STAGE_STYLE[task.stage]}`}>{task.stageLabel}</span>
                            </div>
                            <div className="text-[11px] text-gray-500 truncate mt-0.5">
                                {task.executor.startsWith('native:') ? task.executor.slice(7).replace(':', ' / ') : task.executor} · {task.waitingReason}
                            </div>
                        </button>
                    ))}
                </div>

                <div className="min-w-0">
                    {!detail ? (
                        <div className="text-sm text-gray-500">{t('central.agent.pick', 'Escolha uma tarefa para ver o andamento, o diff e o resultado do teste.')}</div>
                    ) : (
                        <div className="rounded-xl border border-gray-200 dark:border-base-300 bg-white dark:bg-base-100 p-5 space-y-4">
                            <div className="flex items-start gap-3">
                                <div className="min-w-0 flex-1">
                                    <div className="font-semibold text-gray-900 dark:text-white">{detail.title}</div>
                                    <div className="text-xs text-gray-500 mt-1 flex flex-wrap gap-x-3 gap-y-1">
                                        <span className={`px-1.5 py-0.5 rounded ${STAGE_STYLE[detail.stage]}`}>{detail.stageLabel}</span>
                                        <span>{t('central.agent.attempt', 'tentativa')} {detail.attempt}</span>
                                        {detail.worktree && <span className="inline-flex items-center gap-1 font-mono"><GitBranch size={11} /> {detail.worktree.branch} ← {short(detail.worktree.baseSha)}</span>}
                                    </div>
                                    <div className="text-sm text-gray-600 dark:text-gray-300 mt-2">{detail.waitingReason || detail.lastReason}</div>
                                </div>
                                <button onClick={() => navigate('/orchestration')} className="btn btn-xs btn-ghost" title={t('central.agent.open_orq', 'Abrir na Orquestração')}>
                                    <ExternalLink size={12} /> {t('central.agent.open_orq', 'Abrir na Orquestração')}
                                </button>
                            </div>

                            {actions.length > 0 && (
                                <div className="flex flex-wrap gap-2">
                                    {actions.map((a, i) => (
                                        <button
                                            key={i}
                                            disabled={busy}
                                            onClick={() => act(detail, a)}
                                            className={`btn btn-sm ${a.choice === 'approve' || a.action === 'start' ? 'btn-primary' : ''}`}
                                        >
                                            {a.label}{a.sha ? ` ${short(a.sha)}` : ''}
                                        </button>
                                    ))}
                                </div>
                            )}

                            {delivery && (
                                <div className="space-y-2">
                                    <div className="flex flex-wrap items-center gap-3 text-sm">
                                        <span className="font-mono text-xs">{short(delivery.headSha)}</span>
                                        {check && (
                                            <span className={check.status === 'passed' ? 'text-emerald-600 dark:text-emerald-400' : check.status === 'running' ? 'text-blue-500' : 'text-red-500'}>
                                                {t(`central.agent.check_${check.status}`, check.status)}
                                                {check.exitCode !== null ? ` (${t('central.agent.exit', 'código')} ${check.exitCode})` : ''}
                                            </span>
                                        )}
                                        <span className="text-xs text-gray-500">{delivery.diffStat}</span>
                                    </div>
                                    {delivery.summary && (
                                        <div className="text-sm whitespace-pre-wrap rounded-lg bg-gray-50 dark:bg-base-200 p-3 max-h-48 overflow-auto">{delivery.summary}</div>
                                    )}
                                    {detail.diff && <DiffView diff={detail.diff} />}
                                    {detail.checkLogTail && (
                                        <details>
                                            <summary className="text-xs text-gray-500 cursor-pointer">{t('central.agent.check_log', 'Saída do teste')}</summary>
                                            <pre className="text-[11px] bg-gray-50 dark:bg-base-300 p-3 rounded-lg max-h-64 overflow-auto whitespace-pre-wrap">{detail.checkLogTail}</pre>
                                        </details>
                                    )}
                                </div>
                            )}

                            {detail.executorLogTail && (
                                <details open={ACTIVE.includes(detail.stage) || !delivery}>
                                    <summary className="text-xs text-gray-500 cursor-pointer">{t('central.agent.agent_log', 'O que o agente está fazendo')}</summary>
                                    <pre className="text-[11px] bg-gray-50 dark:bg-base-300 p-3 rounded-lg max-h-72 overflow-auto whitespace-pre-wrap">{detail.executorLogTail}</pre>
                                </details>
                            )}
                        </div>
                    )}
                </div>
            </section>
        </div>
    );
}
