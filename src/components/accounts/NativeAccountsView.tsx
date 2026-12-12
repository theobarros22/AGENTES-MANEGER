import { FormEvent, useEffect, useState } from 'react';
import { Link } from 'react-router-dom';
import { motion } from 'framer-motion';
import { Plus, RefreshCw, Users } from 'lucide-react';
import Antigravity from '@lobehub/icons/es/Antigravity';
import { cn } from '../../utils/cn';
import { useAccountStore } from '../../stores/useAccountStore';
import { type NativeProvider, nativeServiceName, useNativeAccountsStore } from '../../stores/useNativeAccountsStore';
import NativeAccountTable, { NativeIcon } from './NativeAccountTable';
import EmptyState from '../common/EmptyState';
import { showToast } from '../common/ToastContainer';

export type AccountService = 'antigravity' | NativeProvider;

/** Mantém a lista de contas nativas atualizada enquanto a tela está aberta. */
export function useNativeAccountsPolling() {
    const fetchAccounts = useNativeAccountsStore(state => state.fetchAccounts);
    useEffect(() => {
        void fetchAccounts();
        const refresh = () => { if (!document.hidden) void fetchAccounts(); };
        const timer = window.setInterval(refresh, 60_000);
        window.addEventListener('focus', refresh);
        return () => {
            window.clearInterval(timer);
            window.removeEventListener('focus', refresh);
        };
    }, [fetchAccounts]);
}

/** Primeiro controle da barra da página Contas: qual serviço a lista mostra. */
export function AccountServiceSwitch({ value, onChange }: { value: AccountService; onChange: (next: AccountService) => void }) {
    const antigravity = useAccountStore(state => state.accounts.length);
    const native = useNativeAccountsStore(state => state.accounts);
    const loaded = useNativeAccountsStore(state => state.loaded);
    useNativeAccountsPolling();
    const options: { key: AccountService; label: string; count: number | null; icon: React.ReactNode }[] = [
        { key: 'antigravity', label: 'Antigravity', count: antigravity, icon: <Antigravity size={14} aria-hidden="true" /> },
        { key: 'claude', label: 'Claude Code', count: loaded ? native.filter(a => a.provider === 'claude').length : null, icon: <NativeIcon provider="claude" size={14} /> },
        { key: 'codex', label: 'Codex', count: loaded ? native.filter(a => a.provider === 'codex').length : null, icon: <NativeIcon provider="codex" size={14} /> },
    ];
    return (
        <div role="tablist" aria-label="Serviço das contas" className="flex gap-0.5 bg-gray-100/80 dark:bg-base-200 p-1 rounded-xl border border-gray-200/50 dark:border-white/5 shrink-0">
            {options.map(option => {
                const selected = value === option.key;
                return (
                    <button
                        key={option.key}
                        type="button"
                        role="tab"
                        aria-selected={selected}
                        onClick={() => onChange(option.key)}
                        title={`${option.label}${option.count !== null ? ` (${option.count})` : ''}`}
                        className={cn(
                            'px-2.5 py-1.5 rounded-lg text-xs font-medium transition-colors flex items-center gap-1.5 whitespace-nowrap',
                            selected
                                ? 'bg-white dark:bg-base-100 text-night-950 dark:text-night-50 shadow-sm ring-1 ring-black/5 dark:ring-white/10'
                                : 'text-gray-500 dark:text-gray-400 hover:text-gray-900 dark:hover:text-gray-200 hover:bg-gray-200/50 dark:hover:bg-base-300',
                        )}
                    >
                        <span className={cn('shrink-0', !selected && 'opacity-70')}>{option.icon}</span>
                        <span className="hidden md:inline">{option.label}</span>
                        <span className={cn(
                            'px-1.5 py-0.5 rounded-md text-[10px] font-bold tabular-nums',
                            selected ? 'bg-signal-500/15 text-signal-600 dark:text-signal-400' : 'bg-gray-200 dark:bg-gray-700 text-gray-500 dark:text-gray-400',
                        )}>
                            {option.count ?? '…'}
                        </span>
                    </button>
                );
            })}
        </div>
    );
}

const toolbarButton = 'px-2.5 py-2 bg-white dark:bg-base-100 border border-gray-200 dark:border-base-300 text-gray-700 dark:text-gray-200 text-xs font-medium rounded-lg hover:bg-gray-50 dark:hover:bg-base-200 transition-colors flex items-center gap-1.5 shadow-2xs disabled:opacity-60';

/** A mesma página Contas, listando os perfis do Claude Code ou do Codex. */
export function NativeAccountsView({ provider, serviceSwitch }: { provider: NativeProvider; serviceSwitch: React.ReactNode }) {
    const { accounts, loaded, loading, error, fetchAccounts, addProfile } = useNativeAccountsStore();
    const [adding, setAdding] = useState(false);
    const [label, setLabel] = useState('');
    const [saving, setSaving] = useState(false);
    const service = nativeServiceName(provider);
    const rows = accounts.filter(a => a.provider === provider);
    const active = rows.find(a => a.active);

    const submit = async (event: FormEvent) => {
        event.preventDefault();
        if (!label.trim()) return;
        setSaving(true);
        try {
            await addProfile(provider, label.trim());
            setLabel('');
            setAdding(false);
            showToast('Perfil cadastrado. Clique em Entrar na linha dele para autorizar a conta no CLI oficial.', 'success');
        } catch (e) {
            showToast(String(e), 'error');
        } finally {
            setSaving(false);
        }
    };

    return (
        <motion.div
            initial={{ opacity: 0, y: 10 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{ duration: 0.2, ease: 'easeOut' }}
            className="h-full flex flex-col p-5 gap-4 max-w-7xl mx-auto w-full"
        >
            <div className="flex-none flex flex-wrap items-center gap-2">
                {serviceSwitch}
                <p className="text-xs text-night-500 min-w-0 truncate">
                    {active ? <>Conta ativa: <span className="text-night-800 dark:text-night-200">{active.email || active.label}</span>. Você escolhe qual usar; nada troca sozinho.</>
                        : rows.length > 0 ? `Nenhuma conta ativa de ${service}. Clique em Alternar numa linha para escolher.` : null}
                </p>
                <div className="flex-1 min-w-[8px]" />
                <div className="flex items-center gap-1.5 shrink-0">
                    {adding ? (
                        <form onSubmit={submit} className="flex items-center gap-1.5">
                            <label htmlFor="native-new-profile" className="sr-only">Nome do perfil</label>
                            <input
                                id="native-new-profile"
                                autoFocus
                                required
                                maxLength={80}
                                value={label}
                                onChange={e => setLabel(e.target.value)}
                                onKeyDown={e => { if (e.key === 'Escape') setAdding(false); }}
                                placeholder="Nome do perfil, ex.: Pessoal"
                                className="h-9 w-52 px-3 text-xs rounded-lg bg-white dark:bg-base-100 border border-gray-200 dark:border-base-300 text-night-950 dark:text-night-50"
                            />
                            <button type="submit" disabled={saving} className={toolbarButton}>Cadastrar</button>
                        </form>
                    ) : (
                        <button type="button" className={toolbarButton} onClick={() => setAdding(true)} title={`Adicionar conta de ${service}`}>
                            <Plus className="w-3.5 h-3.5" aria-hidden="true" />
                            <span className="hidden lg:inline">Adicionar</span>
                        </button>
                    )}
                    <button type="button" className={toolbarButton} disabled={loading} onClick={() => void fetchAccounts(true)} title="Atualizar login e cota de todas">
                        <RefreshCw className={cn('w-3.5 h-3.5', loading && 'animate-spin')} aria-hidden="true" />
                        <span className="hidden lg:inline">Atualizar todas</span>
                    </button>
                    <div className="w-px h-4 bg-gray-200 dark:bg-gray-700 self-center mx-0.5 shrink-0" />
                    <Link to="/native-agents" className={toolbarButton} title="Tarefas e modelos em Agentes">
                        <Users className="w-3.5 h-3.5" aria-hidden="true" />
                        <span className="hidden lg:inline">Abrir Agentes</span>
                    </Link>
                </div>
            </div>

            {error && (
                <div role="alert" className="flex-none rounded-xl border border-rose-500/40 bg-rose-500/10 text-rose-700 dark:text-rose-300 px-4 py-3 text-sm">
                    Não foi possível ler as contas de {service}: {error}
                </div>
            )}

            <div className="flex-1 min-h-0 relative">
                {!loaded ? (
                    <div className="h-full flex items-center justify-center text-sm text-night-500" role="status">Lendo as contas de {service}…</div>
                ) : rows.length === 0 ? (
                    <div className="h-full flex items-center justify-center">
                        <EmptyState
                            icon={Users}
                            title={`Nenhuma conta de ${service}`}
                            description={`Clique em Adicionar, dê um nome ao perfil e depois em Entrar para fazer o login no ${service} oficial.`}
                        />
                    </div>
                ) : (
                    <div className="h-full bg-white dark:bg-base-100 rounded-2xl shadow-sm border border-gray-100 dark:border-base-200 flex flex-col overflow-hidden">
                        <div className="flex-1 overflow-y-auto">
                            <NativeAccountTable accounts={rows} />
                        </div>
                    </div>
                )}
            </div>

            <div className="flex-none text-xs text-night-500 px-1">
                Mostrando {rows.length} {rows.length === 1 ? 'conta' : 'contas'} de {service}. A cota vem do próprio provedor para cada login e é atualizada a cada minuto.
            </div>
        </motion.div>
    );
}
