import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Bot, Loader2, Play, Plus, Split, Trash2, Users, GitCompare } from 'lucide-react';
import { call, Project as OrqProject, TaskView } from '../orchestration/shared';
import { errorText, ProjectView } from './api';
import { AgentSlot, buildRequest, LETTERS, Mode, Provider } from './agentTask';

export type { AgentSlot, Mode, Provider };

const ACTOR = 'central';

export function savedModel(p: Provider): string {
    return localStorage.getItem(`central_agent_model_${p}`) ?? (p === 'claude' ? 'sonnet' : '');
}

/** Agentes do formulário ao trocar de modo: um só, ou pelo menos dois (comparar/equipe). */
function slotsFor(m: Mode, prev: AgentSlot[]): AgentSlot[] {
    const provider = (localStorage.getItem('central_agent_provider') as Provider) || 'claude';
    const first = prev[0] ?? { provider, model: savedModel(provider) };
    if (m === 'single') return [{ provider: first.provider, model: first.model }];
    if (m === 'split') return prev.length >= 1 ? prev.map(({ provider, model }) => ({ provider, model })) : [first];
    if (prev.length >= 2) return prev;
    const other: Provider = first.provider === 'claude' ? 'codex' : 'claude';
    return m === 'compare'
        ? [first, { provider: other, model: savedModel(other) }]
        : [first, { provider: first.provider, model: first.model, role: 'reviewer' }];
}

interface Props {
    project: ProjectView | undefined;
    orqProject: OrqProject | undefined;
    initialText?: string;
    onCreated: (taskId: string | null) => void;
}

/** Formulário "Pedir aos agentes": um agente, 2 a 4 comparando, ou uma equipe com revisão. */
export default function AgentForm({ project, orqProject, initialText, onCreated }: Props) {
    const { t } = useTranslation();
    const [mode, setMode] = useState<Mode>(() => (localStorage.getItem('central_agent_mode') as Mode) || 'single');
    const [slots, setSlots] = useState<AgentSlot[]>(() => slotsFor(mode, []));
    const [brief, setBrief] = useState(initialText ?? '');
    const [verify, setVerify] = useState('');
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);

    useEffect(() => { if (initialText) setBrief(initialText); }, [initialText]);

    const chooseMode = (m: Mode) => {
        setMode(m);
        localStorage.setItem('central_agent_mode', m);
        setSlots(prev => slotsFor(m, prev));
    };

    const update = (i: number, patch: Partial<AgentSlot>) =>
        setSlots(prev => prev.map((s, j) => (j === i ? { ...s, ...patch, ...(patch.provider ? { model: savedModel(patch.provider) } : {}) } : s)));

    const max = mode === 'single' ? 1 : 4;
    const min = mode === 'single' || mode === 'split' ? 1 : 2;
    const [parts, setParts] = useState(3);
    const ready = !!project && !!brief.trim() && slots.every(s => s.model.trim()) && (!!orqProject || !!verify.trim());

    const submit = async () => {
        if (!project || !ready || busy) return;
        setBusy(true);
        setError(null);
        try {
            let orqId = orqProject?.id;
            if (!orqId) {
                const created = await call<OrqProject>({
                    action: 'create_project', name: project.name, repoPath: project.path,
                    baseRef: 'HEAD', verifyCommand: verify.trim(), executorCommand: '',
                });
                orqId = created.id;
            }
            slots.forEach(s => localStorage.setItem(`central_agent_model_${s.provider}`, s.model.trim()));
            localStorage.setItem('central_agent_provider', slots[0].provider);
            const result = await call<Record<string, unknown>>(buildRequest(mode, orqId, brief, slots, parts));
            let taskId: string | null = null;
            if (mode === 'single') {
                taskId = (result as unknown as TaskView).id;
                await call({ action: 'start', taskId, actor: ACTOR });
            } else if (mode === 'compare') {
                const candidates = (result.candidates ?? []) as { taskId?: string; id?: string }[];
                taskId = candidates[0]?.taskId ?? candidates[0]?.id ?? null;
            } else if (mode === 'team') {
                const task = (result.task ?? result) as { id?: string; taskId?: string };
                taskId = task.taskId ?? task.id ?? null;
            }
            setBrief('');
            onCreated(taskId);
        } catch (e) {
            setError(errorText(e));
        } finally {
            setBusy(false);
        }
    };

    const modes: { id: Mode; label: string; hint: string; icon: typeof Bot }[] = [
        { id: 'single', label: t('central.agent.mode_single', 'Um agente'), hint: t('central.agent.mode_single_hint', 'Um agente faz a tarefa'), icon: Bot },
        { id: 'compare', label: t('central.agent.mode_compare', 'Comparar'), hint: t('central.agent.mode_compare_hint', '2 a 4 agentes tentam a mesma tarefa; você escolhe o melhor'), icon: GitCompare },
        { id: 'team', label: t('central.agent.mode_team', 'Equipe'), hint: t('central.agent.mode_team_hint', 'Um agente programa; os outros revisam e testam o mesmo SHA'), icon: Users },
        { id: 'split', label: t('central.agent.mode_split', 'Dividir'), hint: t('central.agent.mode_split_hint', 'O primeiro agente divide a tarefa; cada parte vai para um agente e o app junta e testa tudo'), icon: Split },
    ];

    return (
        <div className="space-y-3">
            <div className="grid gap-2 sm:grid-cols-2 xl:grid-cols-4" role="radiogroup">
                {modes.map(m => (
                    <button
                        key={m.id}
                        role="radio"
                        aria-checked={mode === m.id}
                        onClick={() => chooseMode(m.id)}
                        className={`text-left rounded-lg border px-3 py-2 ${mode === m.id ? 'border-blue-500 bg-blue-50 dark:bg-base-200' : 'border-gray-200 dark:border-base-300 hover:border-gray-300'}`}
                    >
                        <div className="flex items-center gap-2 text-sm font-medium text-gray-900 dark:text-white"><m.icon size={14} /> {m.label}</div>
                        <div className="text-[11px] text-gray-500 mt-0.5">{m.hint}</div>
                    </button>
                ))}
            </div>

            <div className="space-y-2">
                {slots.map((s, i) => (
                    <div key={i} className="flex flex-wrap items-center gap-2">
                        <span className="w-24 text-xs text-gray-500 shrink-0">
                            {mode === 'compare' ? `${t('central.agent.agent', 'Agente')} ${LETTERS[i]}` : mode === 'split' ? (i === 0 ? t('central.agent.planner', 'Planeja e faz') : `${t('central.agent.agent', 'Agente')} ${i + 1}`) : mode === 'team' ? (i === 0 ? 'Dev' : (s.role === 'qa' ? 'QA' : t('central.agent.reviewer', 'Revisor'))) : t('central.agent.agent', 'Agente')}
                        </span>
                        {mode === 'team' && i > 0 && (
                            <select value={s.role ?? 'reviewer'} onChange={e => update(i, { role: e.target.value as 'reviewer' | 'qa' })} className="select select-sm select-bordered w-28">
                                <option value="reviewer">{t('central.agent.reviewer', 'Revisor')}</option>
                                <option value="qa">QA</option>
                            </select>
                        )}
                        <select value={s.provider} onChange={e => update(i, { provider: e.target.value as Provider })} className="select select-sm select-bordered w-36">
                            <option value="claude">Claude Code</option>
                            <option value="codex">Codex</option>
                        </select>
                        <input
                            value={s.model}
                            onChange={e => setSlots(prev => prev.map((x, j) => (j === i ? { ...x, model: e.target.value } : x)))}
                            spellCheck={false}
                            placeholder={s.provider === 'claude' ? 'sonnet' : 'gpt-5-codex'}
                            aria-label={t('central.agent.model', 'Modelo da sua assinatura')}
                            className="input input-sm input-bordered flex-1 min-w-32 font-mono"
                        />
                        {slots.length > min && (
                            <button onClick={() => setSlots(prev => prev.filter((_, j) => j !== i))} className="p-1 text-gray-400 hover:text-red-500" title={t('central.agent.remove_agent', 'Tirar este agente')}>
                                <Trash2 size={14} />
                            </button>
                        )}
                    </div>
                ))}
                {slots.length < max && (
                    <button
                        onClick={() => setSlots(prev => [...prev, mode === 'team' ? { ...prev[0], role: 'qa' } : { provider: prev[0].provider, model: prev[0].model }])}
                        className="btn btn-xs btn-ghost"
                    >
                        <Plus size={12} /> {mode === 'team' ? t('central.agent.add_reviewer', 'Adicionar revisor') : t('central.agent.add_agent', 'Adicionar agente')}
                    </button>
                )}
            </div>

            {mode === 'split' && (
                <label className="flex items-center gap-2 text-xs text-gray-500">
                    {t('central.agent.parts', 'Dividir em até')}
                    <select value={parts} onChange={e => setParts(Number(e.target.value))} className="select select-xs select-bordered w-16">
                        {[2, 3, 4, 5, 6].map(n => <option key={n} value={n}>{n}</option>)}
                    </select>
                    {t('central.agent.parts_suffix', 'partes. No fim, as partes são juntadas num branch e o teste do projeto roda no resultado.')}
                </label>
            )}

            {project && !orqProject && (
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
            <div className="flex flex-wrap items-center gap-3">
                <button onClick={submit} disabled={busy || !ready} className="btn btn-sm btn-primary">
                    {busy ? <Loader2 size={14} className="animate-spin" /> : <Play size={14} />}
                    {mode === 'single' ? t('central.agent.submit', 'Enviar ao agente') : t('central.agent.submit_many', 'Enviar aos agentes')}
                </button>
                <span className="text-xs text-gray-500 flex-1 min-w-64">
                    {t('central.agent.account_note', 'Usa a conta ativa do serviço na página Agentes. Se o limite da assinatura acabar, a tarefa para; ela não passa para outra conta.')}
                    {mode !== 'single' && ` ${t('central.agent.one_at_a_time', 'O supervisor roda um agente por vez; os outros esperam a vez.')}`}
                </span>
            </div>
        </div>
    );
}
