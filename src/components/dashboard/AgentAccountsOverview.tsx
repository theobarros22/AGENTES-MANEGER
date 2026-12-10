import { useEffect, useState } from 'react';
import { Link } from 'react-router-dom';
import Antigravity from '@lobehub/icons/es/Antigravity';
import ClaudeCode from '@lobehub/icons/es/ClaudeCode';
import Codex from '@lobehub/icons/es/Codex';
import type { Account } from '../../types/account';
import { request } from '../../utils/request';

type Provider = 'claude' | 'codex';
type Profile = { id: string; provider: Provider; label: string; enabled: boolean; depleted: boolean };
type Job = { status: string; profile_id?: string };
type Auth = { authenticated: boolean };
type Row = { id: string; label: string; status: string; connected: boolean };

const call = <T,>(payload: Record<string, unknown>) => request<T>('native_agents_command', { payload });

function AgentCard({ title, logo: Logo, rows, to, state }: {
    title: string;
    logo: typeof Antigravity.Color;
    rows: Row[];
    to: string;
    state?: string;
}) {
    return (
        <article className="min-w-0 rounded-2xl border border-base-content/10 bg-base-200 p-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <h3 className="flex items-center gap-2 font-semibold">
                    <Logo size={24} aria-hidden="true" focusable="false" />
                    {title}
                </h3>
                <Link to={to} className="link text-xs" aria-label={`Gerenciar contas de ${title}`}>Gerenciar</Link>
            </div>
            {state ? <p role="status" className="mt-3 text-sm opacity-75">{state}</p> : (
                <>
                    <p className="mt-2 text-xs opacity-75">{rows.filter(row => row.connected).length} de {rows.length} conectadas</p>
                    {rows.length > 0 && (
                        <ul className="mt-2 divide-y divide-base-content/10">
                            {rows.map(row => (
                                <li key={row.id} className="flex flex-wrap items-center justify-between gap-x-2 gap-y-1 py-2 text-sm">
                                    <span className="min-w-0 break-all font-medium">{row.label}</span>
                                    <span className="rounded-md bg-base-300 px-2 py-1 text-xs">{row.status}</span>
                                </li>
                            ))}
                        </ul>
                    )}
                </>
            )}
        </article>
    );
}

export default function AgentAccountsOverview({ accounts, currentId }: { accounts: Account[]; currentId?: string }) {
    const [native, setNative] = useState<{ claude: Row[]; codex: Row[] }>();
    const [error, setError] = useState(false);

    useEffect(() => {
        let stopped = false;
        let busy = false;
        const refresh = async () => {
            if (busy || document.hidden) return;
            busy = true;
            try {
                const { profiles, jobs } = await call<{ profiles: Profile[]; jobs: Job[] }>({ action: 'snapshot' });
                const running = new Set(jobs.filter(job => job.status === 'running').map(job => job.profile_id));
                const rows = await Promise.all(profiles.map(async profile => {
                    const auth = await call<Auth>({ action: 'auth', id: profile.id }).catch(() => undefined);
                    const status = !profile.enabled ? 'Desativada'
                        : profile.depleted ? 'Cota esgotada'
                        : running.has(profile.id) ? 'Em uso'
                        : !auth ? 'Login não verificado'
                        : auth.authenticated ? 'Conectada' : 'Login necessário';
                    return { id: profile.id, label: profile.label, status, connected: auth?.authenticated === true, provider: profile.provider };
                }));
                if (!stopped) {
                    setNative({ claude: rows.filter(row => row.provider === 'claude'), codex: rows.filter(row => row.provider === 'codex') });
                    setError(false);
                }
            } catch {
                if (!stopped) setError(true);
            } finally {
                busy = false;
            }
        };
        void refresh();
        const timer = window.setInterval(refresh, 30_000);
        window.addEventListener('focus', refresh);
        return () => {
            stopped = true;
            window.clearInterval(timer);
            window.removeEventListener('focus', refresh);
        };
    }, []);

    const antigravity = accounts.map(account => ({
        id: account.id,
        label: account.custom_label || account.email,
        connected: !account.disabled && !account.banned && !account.validation_blocked && !account.quota?.is_forbidden,
        status: account.banned || account.validation_blocked || account.quota?.is_forbidden ? 'Bloqueada'
            : account.disabled ? 'Desativada'
            : account.id === currentId ? 'Conta atual'
            : account.proxy_disabled || account.manual_proxy_disabled ? 'Conectada · fora do proxy' : 'Conectada',
    }));
    const state = error ? 'Falha ao consultar os perfis locais.' : !native ? 'Verificando logins…' : undefined;

    return (
        <section aria-labelledby="dashboard-connected-accounts">
            <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
                <h2 id="dashboard-connected-accounts" className="text-base font-semibold">Contas conectadas</h2>
                <Link to="/api-providers" className="link text-sm">Provedores de API</Link>
            </div>
            <div className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,16rem),1fr))] gap-3">
                <AgentCard title="Antigravity" logo={Antigravity.Color} rows={antigravity} to="/accounts" />
                <AgentCard title="Claude Code" logo={ClaudeCode.Color} rows={native?.claude ?? []} to="/native-agents" state={state} />
                <AgentCard title="Codex" logo={Codex.Color} rows={native?.codex ?? []} to="/native-agents" state={state} />
            </div>
        </section>
    );
}
