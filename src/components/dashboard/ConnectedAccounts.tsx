/**
 * Painel: um cartão por serviço (Antigravity, Claude Code, Codex) com as contas conectadas,
 * o estado de cada uma e a cota que sobra na janela de 5 horas. "Gerenciar" abre a página
 * Contas já no serviço do cartão.
 */
import { Link } from 'react-router-dom';
import Antigravity from '@lobehub/icons/es/Antigravity';
import type { Account } from '../../types/account';
import { getAccountTier } from '../../types/account';
import { isAccountAbnormal } from '../../utils/accountStatus';
import { getGroupQuotaSummaries } from '../../utils/quotaDisplay';
import { cn } from '../../utils/cn';
import { nativeAccountStatus, useNativeAccountsStore } from '../../stores/useNativeAccountsStore';
import { useNativeAccountsPolling } from '../accounts/NativeAccountsView';
import { NativeIcon } from '../accounts/NativeAccountTable';

type Row = { id: string; label: string; status: string; connected: boolean; current: boolean; quota?: number | null };

function quotaTone(value?: number | null) {
    if (value === undefined || value === null) return 'text-night-500';
    if (value <= 10) return 'text-rose-600 dark:text-rose-400';
    if (value <= 40) return 'text-amber-600 dark:text-amber-400';
    return 'text-night-950 dark:text-night-100';
}

function ServiceCard({ title, icon, rows, service, state }: {
    title: string;
    icon: React.ReactNode;
    rows: Row[];
    service: 'antigravity' | 'claude' | 'codex';
    state?: string;
}) {
    return (
        <article className="min-w-0 rounded-2xl border border-night-950/[0.08] dark:border-white/[0.08] bg-white dark:bg-night-900 p-4">
            <div className="flex items-center justify-between gap-2">
                <h3 className="flex items-center gap-2 text-[15px] font-medium text-night-950 dark:text-night-50">
                    <span className="text-night-500">{icon}</span>
                    {title}
                </h3>
                <Link
                    to="/accounts"
                    state={{ service }}
                    className="text-xs text-night-600 dark:text-night-400 hover:text-night-950 dark:hover:text-night-50 transition-colors"
                    aria-label={`Gerenciar contas de ${title}`}
                >
                    Gerenciar
                </Link>
            </div>
            {state ? (
                <p role="status" className="mt-3 text-sm text-night-500">{state}</p>
            ) : (
                <>
                    <p className="mt-1 text-xs text-night-500 tabular-nums">
                        {rows.filter(row => row.connected).length} de {rows.length} conectadas
                    </p>
                    {rows.length > 0 && (
                        <ul className="mt-2 divide-y divide-night-950/[0.06] dark:divide-white/[0.06]">
                            {rows.map(row => (
                                <li key={row.id} className="flex items-center justify-between gap-2 py-2 text-sm">
                                    <span className="min-w-0 flex items-center gap-2">
                                        {row.current && <span className="live-dot text-emerald-500 dark:text-emerald-400 shrink-0" aria-hidden="true" />}
                                        <span className="truncate text-night-900 dark:text-night-100" title={row.label}>{row.label}</span>
                                    </span>
                                    <span className="flex items-center gap-2 shrink-0">
                                        {row.quota !== undefined && (
                                            <span className={cn('font-mono text-xs tabular-nums', quotaTone(row.quota))} title="Cota restante na janela de 5 horas">
                                                {row.quota === null ? '—' : `${row.quota}%`}
                                            </span>
                                        )}
                                        <span className="rounded-md bg-night-100 dark:bg-night-800 px-2 py-0.5 text-[11px] text-night-700 dark:text-night-300">{row.status}</span>
                                    </span>
                                </li>
                            ))}
                        </ul>
                    )}
                </>
            )}
        </article>
    );
}

export default function ConnectedAccounts({ accounts, currentId }: { accounts: Account[]; currentId?: string }) {
    const native = useNativeAccountsStore(state => state.accounts);
    const loaded = useNativeAccountsStore(state => state.loaded);
    const error = useNativeAccountsStore(state => state.error);
    useNativeAccountsPolling();

    const antigravity: Row[] = accounts.map(account => {
        const blocked = isAccountAbnormal(account);
        const five = getGroupQuotaSummaries(account.quota?.quota_groups, account.quota?.models, getAccountTier(account)).map(s => s.fiveHour?.percentage).filter((v): v is number => typeof v === 'number');
        return {
            id: account.id,
            label: account.custom_label || account.email,
            connected: !account.disabled && !blocked,
            current: account.id === currentId,
            quota: five.length ? Math.min(...five) : null,
            status: blocked ? 'Bloqueada'
                : account.disabled ? 'Desativada'
                : account.id === currentId ? 'Conta atual'
                : account.proxy_disabled ? 'Fora do proxy' : 'Conectada',
        };
    });
    const nativeRows = (provider: 'claude' | 'codex'): Row[] => native
        .filter(account => account.provider === provider)
        .map(account => ({
            id: account.id,
            label: account.label,
            connected: account.connected,
            current: account.active,
            quota: account.five_hour ? account.five_hour.remaining_percent : null,
            status: nativeAccountStatus(account),
        }));
    const state = !loaded ? 'Lendo as contas…' : error && native.length === 0 ? 'Não foi possível ler os perfis locais.' : undefined;

    return (
        <section aria-labelledby="dashboard-connected-accounts" className="space-y-3">
            <div className="flex items-center justify-between gap-2">
                <h2 id="dashboard-connected-accounts" className="text-[15px] font-medium text-night-950 dark:text-night-50">Contas conectadas</h2>
                <Link to="/api-proxy" className="text-xs text-night-600 dark:text-night-400 hover:text-night-950 dark:hover:text-night-50 transition-colors">Provedores de API</Link>
            </div>
            <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
                <ServiceCard title="Antigravity" icon={<Antigravity size={18} aria-hidden="true" />} rows={antigravity} service="antigravity" />
                <ServiceCard title="Claude Code" icon={<NativeIcon provider="claude" size={18} />} rows={nativeRows('claude')} service="claude" state={state} />
                <ServiceCard title="Codex" icon={<NativeIcon provider="codex" size={18} />} rows={nativeRows('codex')} service="codex" state={state} />
            </div>
        </section>
    );
}
