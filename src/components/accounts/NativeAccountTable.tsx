/**
 * Linhas das contas do Claude Code e do Codex no mesmo formato da tabela do Antigravity:
 * conta + etiquetas, barras de cota 5H e Semanal com o tempo para renovar, último uso e ações.
 *
 * Regra combinada: uma conta ativa por serviço, escolhida pela pessoa. "Alternar" só muda a
 * conta ativa quando a pessoa clica; nada aqui troca de conta sozinho ao esgotar a cota.
 */
import { useState } from 'react';
import { AlertTriangle, ArrowLeftRight, LogIn, Power, RefreshCw } from 'lucide-react';
import ClaudeCode from '@lobehub/icons/es/ClaudeCode';
import Codex from '@lobehub/icons/es/Codex';
import { cn } from '../../utils/cn';
import { GroupQuotaCard } from './GroupQuotaCard';
import type { GroupQuotaSummary } from '../../utils/quotaDisplay';
import {
    type NativeAccount,
    type NativeQuotaWindow,
    nativeServiceName,
    useNativeAccountsStore,
} from '../../stores/useNativeAccountsStore';
import { showToast } from '../common/ToastContainer';

const toItem = (window?: NativeQuotaWindow | null) =>
    window ? { percentage: window.remaining_percent, resetTime: window.resets_at ?? undefined } : undefined;

export function nativeQuotaSummary(account: NativeAccount): GroupQuotaSummary {
    return {
        key: 'claude',
        labelKey: '',
        defaultLabel: nativeServiceName(account.provider),
        fiveHour: toItem(account.five_hour),
        weekly: toItem(account.weekly),
        isWeeklyConstrained: account.weekly?.remaining_percent === 0,
        isWeeklyExhausted: account.weekly?.remaining_percent === 0,
    };
}

export const nativeQuotaLabel = (account: NativeAccount) => (account.provider === 'claude' ? 'Claude' : 'Codex');
export const NativeIcon = ({ provider, size = 12, className }: { provider: NativeAccount['provider']; size?: number; className?: string }) =>
    provider === 'claude'
        ? <ClaudeCode size={size} className={className} aria-hidden="true" />
        : <Codex size={size} className={className} aria-hidden="true" />;

const planLabel = (plan?: string | null) => (plan ? plan.replace(/^claude[_-]?/i, '').toUpperCase() : null);

const statusText: Record<string, string> = {
    quota: 'Limite atingido na última tarefa',
    failed: 'Última tarefa falhou',
    completed: 'Última tarefa concluída',
    running: 'Em execução',
};

const actionBase = 'flex items-center justify-center gap-0.5 px-1 py-1 rounded-lg text-xs font-semibold transition-colors shadow-xs border disabled:cursor-not-allowed disabled:opacity-50';

function Row({ account }: { account: NativeAccount }) {
    const { activate, deactivate, login, fetchAccounts, loading } = useNativeAccountsStore();
    const [busy, setBusy] = useState(false);
    const summary = nativeQuotaSummary(account);
    const hasQuota = Boolean(summary.fiveHour || summary.weekly);
    const service = nativeServiceName(account.provider);
    const plan = planLabel(account.plan);

    const act = async (fn: () => Promise<void>, ok?: string) => {
        setBusy(true);
        try {
            await fn();
            if (ok) showToast(ok, 'success');
        } catch (e) {
            showToast(String(e), 'error');
        } finally {
            setBusy(false);
        }
    };

    return (
        <tr className={cn(
            'group transition-colors',
            account.active ? 'bg-signal-500/[0.04]' : 'hover:bg-night-50/60 dark:hover:bg-white/[0.02]',
        )}>
            <td className="pl-2 pr-0 py-1.5 w-8 min-w-[32px] align-middle">
                <div className="flex items-center justify-center w-6 h-6 text-night-500">
                    <NativeIcon provider={account.provider} size={16} />
                </div>
            </td>
            {/* Conta */}
            <td className="px-2 py-1.5 align-middle max-w-[320px]">
                <div className="flex flex-col gap-1 min-w-0">
                    <span className={cn(
                        'font-medium text-sm truncate min-w-0',
                        account.active ? 'text-signal-600 dark:text-signal-400' : 'text-night-950 dark:text-night-50',
                    )} title={account.email || account.label}>
                        {account.email || account.label}
                    </span>
                    <div className="flex flex-wrap items-center gap-1.5 min-w-0">
                        {account.active && (
                            <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md border border-signal-500/30 text-signal-600 dark:text-signal-400 text-[10px] font-medium"
                                title={`Conta ativa de ${service}: é a que as tarefas usam`}>
                                <span className="live-dot" aria-hidden="true" />Ativa
                            </span>
                        )}
                        {plan && (
                            <span className="px-2 py-0.5 rounded-md border border-night-950/[0.12] dark:border-white/[0.12] text-night-700 dark:text-night-200 text-[10px] font-mono">{plan}</span>
                        )}
                        <span className="px-2 py-0.5 rounded-md bg-night-100 dark:bg-night-800 text-night-600 dark:text-night-300 text-[10px] font-medium"
                            title="Nome do perfil">
                            {account.label}
                        </span>
                        {!account.connected && (
                            <span className="px-2 py-0.5 rounded-md border border-amber-500/40 text-amber-600 dark:text-amber-400 text-[10px] font-medium">Login necessário</span>
                        )}
                        {account.running && (
                            <span className="px-2 py-0.5 rounded-md border border-night-950/[0.12] dark:border-white/[0.12] text-night-700 dark:text-night-200 text-[10px] font-medium">Em uso</span>
                        )}
                    </div>
                </div>
            </td>
            {/* Cota */}
            <td className="px-3 py-2 align-middle">
                {hasQuota ? (
                    <div className="max-w-[340px]">
                        <GroupQuotaCard
                            summary={summary}
                            label={nativeQuotaLabel(account)}
                            icon={({ size, className }) => <NativeIcon provider={account.provider} size={size} className={className} />}
                        />
                        {account.source === 'sessao' && (
                            <p className="mt-1 px-1.5 text-[10px] text-night-500" title="Sem resposta do provedor agora; mostrando o último registro do próprio Codex">
                                Último registro do Codex{account.updated_at ? ` · ${new Date(account.updated_at).toLocaleString([], { dateStyle: 'short', timeStyle: 'short' })}` : ''}
                            </p>
                        )}
                    </div>
                ) : (
                    <div className="flex items-center gap-1.5 text-[11px] text-night-500 max-w-[340px]">
                        <AlertTriangle className="w-3 h-3 shrink-0 text-amber-500" aria-hidden="true" />
                        <span className="truncate" title={account.error || undefined}>{account.error || 'Cota ainda não disponível'}</span>
                    </div>
                )}
            </td>
            {/* Último uso */}
            <td className="px-2 py-1 align-middle">
                {account.last_used ? (
                    <div className="flex flex-col" title={account.last_status ? statusText[account.last_status] ?? account.last_status : undefined}>
                        <span className="text-xs font-medium text-night-600 dark:text-night-400 font-mono whitespace-nowrap">
                            {new Date(account.last_used * 1000).toLocaleDateString()}
                        </span>
                        <span className="text-[10px] text-night-500 font-mono whitespace-nowrap leading-tight">
                            {new Date(account.last_used * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}
                            {account.jobs > 0 && ` · ${account.jobs} tarefa${account.jobs > 1 ? 's' : ''}`}
                        </span>
                    </div>
                ) : (
                    <span className="text-xs text-night-500 font-mono">—</span>
                )}
            </td>
            {/* Ações */}
            <td className="px-1 py-1 w-[164px] min-w-[164px] max-w-[164px] text-center align-middle">
                <div className="grid grid-cols-2 gap-1 w-full max-w-[156px] mx-auto">
                    <button
                        type="button"
                        className={cn(actionBase, 'bg-blue-50 dark:bg-blue-900/20 text-blue-600 dark:text-blue-400 hover:bg-blue-100 dark:hover:bg-blue-900/40 border-blue-200/60 dark:border-blue-800/40')}
                        disabled={busy || account.active}
                        onClick={() => void act(() => activate(account.id), `${account.label} agora é a conta ativa de ${service}.`)}
                        title={account.active ? 'Já é a conta ativa' : `Usar ${account.label} nas próximas tarefas de ${service}`}
                    >
                        <ArrowLeftRight className="w-3 h-3 shrink-0" aria-hidden="true" />
                        <span className="truncate">{account.active ? 'Ativa' : 'Alternar'}</span>
                    </button>
                    <button
                        type="button"
                        className={cn(actionBase, 'bg-emerald-50 dark:bg-emerald-900/20 text-emerald-600 dark:text-emerald-400 hover:bg-emerald-100 dark:hover:bg-emerald-900/40 border-emerald-200/60 dark:border-emerald-800/40')}
                        disabled={busy || loading}
                        onClick={() => void act(() => fetchAccounts(true))}
                        title="Atualizar login e cota"
                    >
                        <RefreshCw className={cn('w-3 h-3 shrink-0', loading && 'animate-spin')} aria-hidden="true" />
                        <span className="truncate">Atualizar</span>
                    </button>
                    <button
                        type="button"
                        className={cn(actionBase, 'bg-teal-50 dark:bg-teal-900/20 text-teal-600 dark:text-teal-400 hover:bg-teal-100 dark:hover:bg-teal-900/40 border-teal-200/60 dark:border-teal-800/40')}
                        disabled={busy || !account.active}
                        onClick={() => void act(() => deactivate(account.id), `${account.label} desativada. ${service} fica sem conta ativa até você escolher outra.`)}
                        title={account.active ? 'Desativar esta conta' : 'A conta já está inativa'}
                    >
                        <Power className="w-3 h-3 shrink-0" aria-hidden="true" />
                        <span className="truncate">Desativar</span>
                    </button>
                    <button
                        type="button"
                        className={cn(actionBase, 'bg-gray-50 dark:bg-base-200 text-gray-700 dark:text-gray-300 hover:bg-gray-100 dark:hover:bg-base-300 border-gray-200 dark:border-base-300')}
                        disabled={busy}
                        onClick={() => void act(() => login(account.id), 'Conclua o login na janela do CLI oficial e depois clique em Atualizar.')}
                        title={`Entrar de novo nesta conta pelo ${service} oficial`}
                    >
                        <LogIn className="w-3 h-3 shrink-0" aria-hidden="true" />
                        <span className="truncate">Entrar</span>
                    </button>
                </div>
            </td>
        </tr>
    );
}

export default function NativeAccountTable({ accounts }: { accounts: NativeAccount[] }) {
    const th = 'px-2 py-2 text-left text-xs font-medium text-gray-600 dark:text-gray-300 uppercase tracking-wider whitespace-nowrap';
    return (
        <div className="overflow-x-auto">
            <table className="w-full">
                <thead>
                    <tr className="border-b border-gray-100 dark:border-base-200 bg-gray-50 dark:bg-base-200">
                        <th scope="col" className="pl-2 pr-0 py-2 w-8 min-w-[32px]"><span className="sr-only">Serviço</span></th>
                        <th scope="col" className={cn(th, 'w-[300px]')}>E-mail</th>
                        <th scope="col" className={cn(th, 'px-3')}>Cota</th>
                        <th scope="col" className={cn(th, 'w-[110px]')}>Último uso</th>
                        <th scope="col" className={cn(th, 'text-center w-[164px]')}>Ações</th>
                    </tr>
                </thead>
                <tbody className="divide-y divide-gray-100 dark:divide-base-200">
                    {accounts.map(account => <Row key={account.id} account={account} />)}
                </tbody>
            </table>
        </div>
    );
}
