import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { GitMerge, Loader2, RefreshCw, Split } from 'lucide-react';
import { call, short, SplitView, STAGE_STYLE } from '../orchestration/shared';
import { errorText } from './api';

const STATUS_STYLE: Record<SplitView['status'], string> = {
    planning: 'bg-blue-100 text-blue-700 dark:bg-blue-900/30 dark:text-blue-300',
    plan_error: 'bg-red-100 text-red-700 dark:bg-red-900/30 dark:text-red-300',
    working: 'bg-blue-100 text-blue-700 dark:bg-blue-900/30 dark:text-blue-300',
    ready_to_merge: 'bg-amber-100 text-amber-700 dark:bg-amber-900/30 dark:text-amber-300',
    merging: 'bg-blue-100 text-blue-700 dark:bg-blue-900/30 dark:text-blue-300',
    verifying: 'bg-blue-100 text-blue-700 dark:bg-blue-900/30 dark:text-blue-300',
    in_review: 'bg-emerald-100 text-emerald-700 dark:bg-emerald-900/30 dark:text-emerald-300',
    approved: 'bg-emerald-100 text-emerald-700 dark:bg-emerald-900/30 dark:text-emerald-300',
    integrated: 'bg-gray-100 text-gray-600 dark:bg-base-200 dark:text-gray-400',
    conflict: 'bg-red-100 text-red-700 dark:bg-red-900/30 dark:text-red-300',
    integration_failed: 'bg-red-100 text-red-700 dark:bg-red-900/30 dark:text-red-300',
};

interface Props {
    split: SplitView;
    onOpenTask: (taskId: string) => void;
    onChanged: () => void;
}

/** Uma divisão: o plano, o andamento de cada parte e a integração das partes. */
export default function SplitCard({ split, onOpenTask, onChanged }: Props) {
    const { t } = useTranslation();
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);

    const run = async (payload: Record<string, unknown>) => {
        setBusy(true);
        setError(null);
        try {
            await call({ ...payload, splitId: split.id, actor: 'central' });
        } catch (e) {
            setError(errorText(e));
        } finally {
            setBusy(false);
            onChanged();
        }
    };

    const statusText: Record<SplitView['status'], string> = {
        planning: t('central.split.status_planning', 'Planejando as partes'),
        plan_error: t('central.split.status_plan_error', 'O plano falhou'),
        working: t('central.split.status_working', 'Agentes trabalhando nas partes'),
        ready_to_merge: t('central.split.status_ready', 'Partes prontas para juntar'),
        merging: t('central.split.status_merging', 'Juntando as partes'),
        verifying: t('central.split.status_verifying', 'Testando o resultado junto'),
        in_review: t('central.split.status_review', 'Resultado junto aguardando sua revisão'),
        approved: t('central.split.status_approved', 'Resultado aprovado'),
        integrated: t('central.split.status_integrated', 'Integrado'),
        conflict: t('central.split.status_conflict', 'Conflito ao juntar'),
        integration_failed: t('central.split.status_failed', 'O resultado junto não passou no teste'),
    };
    const done = split.parts.filter(p => p.done).length;

    return (
        <div className="rounded-xl border border-gray-200 dark:border-base-300 bg-white dark:bg-base-100 p-4 space-y-3">
            <div className="flex flex-wrap items-start gap-2">
                <Split size={16} className="text-gray-500 mt-0.5" />
                <div className="min-w-0 flex-1">
                    <div className="text-sm font-medium text-gray-900 dark:text-white">{split.title}</div>
                    <div className="text-xs text-gray-500">
                        {split.parts.length > 0
                            ? t('central.split.progress', '{{done}} de {{total}} partes verificadas', { done, total: split.parts.length })
                            : split.planner === 'manual' ? '' : `${t('central.split.planner', 'Planejador')}: ${split.planner.replace(/^native:/, '').replace(':', '/')}`}
                    </div>
                </div>
                <span className={`text-[11px] px-1.5 py-0.5 rounded ${STATUS_STYLE[split.status]}`}>{statusText[split.status]}</span>
            </div>

            {split.status === 'plan_error' && <div className="text-xs text-red-500 whitespace-pre-wrap">{split.planNote}</div>}

            {split.parts.length > 0 && (
                <ol className="space-y-1">
                    {split.parts.map(p => (
                        <li key={p.index}>
                            <button
                                disabled={!p.taskId}
                                onClick={() => p.taskId && onOpenTask(p.taskId)}
                                className="w-full flex items-center gap-2 rounded-lg px-2 py-1 text-left hover:bg-gray-50 dark:hover:bg-base-200"
                                title={p.brief}
                            >
                                <span className="w-14 shrink-0 text-xs text-gray-500">{t('central.split.part', 'Parte')} {p.index}</span>
                                <span className="flex-1 truncate text-sm text-gray-900 dark:text-gray-100">{p.title}</span>
                                <span className="text-[11px] text-gray-500 font-mono">{p.executor.replace(/^native:/, '').replace(':', '/')}</span>
                                {p.stage && <span className={`text-[10px] px-1.5 py-0.5 rounded ${STAGE_STYLE[p.stage]}`}>{p.stageLabel}</span>}
                            </button>
                        </li>
                    ))}
                </ol>
            )}

            {split.integration && (
                <button
                    onClick={() => onOpenTask(split.integration!.taskId)}
                    className="w-full flex items-center gap-2 rounded-lg border border-gray-200 dark:border-base-300 px-3 py-2 text-left hover:border-blue-500"
                >
                    <GitMerge size={14} className="text-gray-500" />
                    <span className="flex-1 min-w-0">
                        <span className="block text-sm text-gray-900 dark:text-gray-100">
                            {t('central.split.integration', 'Integração das partes')}{split.integration.sha ? ` · ${short(split.integration.sha)}` : ''}
                        </span>
                        <span className="block text-xs text-gray-500 truncate">{split.mergeNote || split.integration.reason}</span>
                    </span>
                    <span className={`text-[10px] px-1.5 py-0.5 rounded ${STAGE_STYLE[split.integration.stage]}`}>{split.integration.stageLabel}</span>
                </button>
            )}

            {error && <div className="text-xs text-red-500">{error}</div>}
            <div className="flex flex-wrap gap-2">
                {split.status === 'plan_error' && (
                    <button disabled={busy} onClick={() => run({ action: 'plan_split' })} className="btn btn-xs">
                        {busy ? <Loader2 size={12} className="animate-spin" /> : <RefreshCw size={12} />} {t('central.split.replan', 'Planejar de novo')}
                    </button>
                )}
                {(split.status === 'ready_to_merge' || split.status === 'conflict' || split.status === 'integration_failed') && (
                    <button disabled={busy} onClick={() => run({ action: 'integrate_split' })} className="btn btn-xs btn-primary">
                        {busy ? <Loader2 size={12} className="animate-spin" /> : <GitMerge size={12} />} {t('central.split.merge', 'Juntar as partes')}
                    </button>
                )}
            </div>
        </div>
    );
}
