import { useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useNavigate } from 'react-router-dom';
import { Bot, ExternalLink, GitBranch, GitCompare, Split, Users } from 'lucide-react';
import { ACTIVE, call, NextAction, Question, short, STAGE_STYLE, TaskView } from '../orchestration/shared';
import { QuestionCard } from '../orchestration/Questions';
import { errorText, ProjectView } from './api';
import AgentForm from './AgentForm';
import { orqProjectFor, OrqData, tasksFor } from './orq';

interface Props {
    projects: ProjectView[];
    orq: OrqData & { refresh: () => Promise<void> };
    draft?: { text: string; projectId: string | null } | null;
    /** Na página do projeto: o formulário e a lista ficam presos a ele. */
    fixedProjectId?: string;
    /** Pedido de fora para abrir uma tarefa (ex.: parte de uma divisão). */
    focus?: { taskId: string; at: number } | null;
    onOpenProjects: () => void;
}

const ACTOR = 'central';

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
 * Pedidos aos agentes nativos (Claude Code / Codex) a partir da Central: um agente, vários
 * comparando ou uma equipe. Cada pedido vira tarefa da orquestração (worktree própria, teste no
 * checkout limpo do SHA entregue e aprovação presa a esse SHA).
 */
export default function AgentPanel({ projects, orq, draft, fixedProjectId, focus, onOpenProjects }: Props) {
    const { t } = useTranslation();
    const navigate = useNavigate();
    const gitProjects = projects.filter(p => p.is_git && p.exists);

    const [selectedId, setSelectedId] = useState<string | null>(null);
    const [detail, setDetail] = useState<TaskView | null>(null);
    const [error, setError] = useState<string | null>(null);
    const [busy, setBusy] = useState(false);
    const [projectId, setProjectId] = useState(fixedProjectId ?? '');

    useEffect(() => { if (draft?.projectId) setProjectId(draft.projectId); }, [draft]);
    useEffect(() => { if (fixedProjectId) setProjectId(fixedProjectId); }, [fixedProjectId]);
    useEffect(() => {
        if (!focus) return;
        setSelectedId(focus.taskId);
        document.getElementById('central-task-detail')?.scrollIntoView({ behavior: 'smooth', block: 'start' });
    }, [focus]);
    useEffect(() => {
        if (!projectId && gitProjects[0]) setProjectId(gitProjects[0].id);
    }, [gitProjects, projectId]);

    const selected = gitProjects.find(p => p.id === projectId);
    const orqProject = selected ? orqProjectFor(selected, orq.projects) : undefined;

    const visibleTasks = useMemo(() => {
        if (fixedProjectId) {
            const p = projects.find(x => x.id === fixedProjectId);
            return p ? tasksFor(p, orq) : [];
        }
        const seen = new Set<string>();
        return projects.flatMap(p => tasksFor(p, orq)).filter(task => !seen.has(task.id) && seen.add(task.id))
            .sort((a, b) => (b.createdAt ?? 0) - (a.createdAt ?? 0));
    }, [orq, projects, fixedProjectId]);

    useEffect(() => {
        if (!selectedId) { setDetail(null); return; }
        let live = true;
        call<TaskView>({ action: 'get_task', taskId: selectedId })
            .then(v => { if (live) setDetail(v); })
            .catch(e => { if (live) setError(errorText(e)); });
        return () => { live = false; };
    }, [selectedId, orq.tasks]);

    const refresh = () => orq.refresh();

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

    const answer = async (q: Question, text: string) => {
        setBusy(true);
        setError(null);
        try {
            await call({ action: 'answer_question', taskId: q.taskId ?? detail?.id, questionId: q.id, answer: text, actor: ACTOR });
        } catch (e) {
            setError(errorText(e));
        } finally {
            setBusy(false);
            void refresh();
        }
    };

    const openInOrchestration = (task: TaskView) => {
        localStorage.setItem('orq_view', task.comparisonId ? 'compare' : task.teamId ? 'teams' : 'tasks');
        navigate('/orchestration');
    };

    const delivery = detail?.currentDelivery;
    const check = delivery?.check;
    const actions = (detail?.nextActions ?? []).filter(a => !['deliver', 'pick_winner', 'answer_question'].includes(a.action));
    const openQuestion = (detail?.questions ?? []).find(q => !q.answer);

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
                        {!fixedProjectId && (
                            <label className="block space-y-1 max-w-md">
                                <span className="text-xs text-gray-500">{t('central.agent.project', 'Projeto')}</span>
                                <select value={projectId} onChange={e => setProjectId(e.target.value)} className="select select-sm select-bordered w-full">
                                    {gitProjects.map(p => <option key={p.id} value={p.id}>{p.name}{p.branch ? ` · ${p.branch}` : ''}</option>)}
                                </select>
                            </label>
                        )}
                        <AgentForm
                            project={selected}
                            orqProject={orqProject}
                            initialText={draft?.text}
                            onCreated={id => { if (id) setSelectedId(id); void refresh(); }}
                        />
                    </>
                )}
                {error && <div className="text-sm text-red-500">{error}</div>}
            </section>

            <section id="central-task-detail" className="grid gap-4 lg:grid-cols-[320px_1fr]">
                <div className="space-y-1">
                    <div className="text-xs uppercase tracking-wide text-gray-500 px-1 pb-1">{t('central.agent.tasks', 'Tarefas')}</div>
                    {visibleTasks.length === 0 && <div className="text-sm text-gray-500 px-1">{t('central.agent.no_tasks', 'Nenhuma tarefa ainda.')}</div>}
                    {visibleTasks.map(task => (
                        <button
                            key={task.id}
                            onClick={() => setSelectedId(task.id)}
                            className={`w-full text-left rounded-lg border px-3 py-2 ${selectedId === task.id ? 'border-blue-500 bg-white dark:bg-base-100' : 'border-gray-200 dark:border-base-300 hover:bg-white dark:hover:bg-base-100'}`}
                        >
                            <div className="flex items-center gap-2">
                                {task.comparisonId && <GitCompare size={12} className="text-gray-500 shrink-0" aria-label={t('central.agent.mode_compare', 'Comparar')} />}
                                {task.splitId && <Split size={12} className="text-gray-500 shrink-0" aria-label={t('central.agent.mode_split', 'Dividir')} />}
                                {task.teamId && <Users size={12} className="text-gray-500 shrink-0" aria-label={t('central.agent.mode_team', 'Equipe')} />}
                                <span className="flex-1 truncate text-sm text-gray-900 dark:text-gray-100">{task.candidateLabel ? `${task.candidateLabel} · ` : ''}{task.title}</span>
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
                                <button onClick={() => openInOrchestration(detail)} className="btn btn-xs btn-ghost" title={t('central.agent.open_orq', 'Abrir na Orquestração')}>
                                    <ExternalLink size={12} /> {t('central.agent.open_orq', 'Abrir na Orquestração')}
                                </button>
                            </div>

                            {openQuestion && (
                                <QuestionCard question={openQuestion} busy={busy} onAnswer={answer} />
                            )}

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
