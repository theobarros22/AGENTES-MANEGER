import { create } from 'zustand';
import { request } from '../utils/request';

/** Contas de assinatura do Claude Code e do Codex (módulo native_agents). */
export type NativeProvider = 'claude' | 'codex';

export interface NativeQuotaWindow {
    used_percent: number;
    remaining_percent: number;
    resets_at?: string | null;
}

export interface NativeAccount {
    id: string;
    provider: NativeProvider;
    label: string;
    /** Conta escolhida pela pessoa para o serviço. Só uma por serviço; nada troca sozinho. */
    active: boolean;
    email?: string | null;
    plan?: string | null;
    connected: boolean;
    five_hour?: NativeQuotaWindow | null;
    weekly?: NativeQuotaWindow | null;
    /** 'api' = consulta ao provedor agora; 'sessao' = último registro do próprio CLI. */
    source?: 'api' | 'sessao' | null;
    updated_at?: string | null;
    error?: string | null;
    last_used?: number | null;
    jobs: number;
    running: boolean;
    last_status?: string | null;
}

interface NativeAccountsState {
    accounts: NativeAccount[];
    loaded: boolean;
    loading: boolean;
    error: string | null;
    lastFetched: number;
    fetchAccounts: (force?: boolean) => Promise<void>;
    activate: (id: string) => Promise<void>;
    deactivate: (id: string) => Promise<void>;
    login: (id: string) => Promise<void>;
    addProfile: (provider: NativeProvider, label: string) => Promise<void>;
}

const call = <T,>(payload: Record<string, unknown>) => request<T>('native_agents_command', { payload });
// A consulta lê a cota de cada conta no provedor; o Painel e a página Contas dividem o resultado.
const FRESH_MS = 60_000;
let inFlight: Promise<void> | null = null;

export const useNativeAccountsStore = create<NativeAccountsState>((set, get) => ({
    accounts: [],
    loaded: false,
    loading: false,
    error: null,
    lastFetched: 0,

    fetchAccounts: async (force = false) => {
        if (inFlight) return inFlight;
        if (!force && get().loaded && Date.now() - get().lastFetched < FRESH_MS) return;
        set({ loading: true });
        inFlight = (async () => {
            try {
                const { accounts } = await call<{ accounts: NativeAccount[] }>({ action: 'overview' });
                set({ accounts, loaded: true, error: null, lastFetched: Date.now() });
            } catch (e) {
                set({ error: String(e), loaded: true, lastFetched: Date.now() });
            } finally {
                set({ loading: false });
                inFlight = null;
            }
        })();
        return inFlight;
    },

    activate: async (id) => {
        await call({ action: 'update', id, enabled: true });
        await get().fetchAccounts(true);
    },
    deactivate: async (id) => {
        await call({ action: 'update', id, enabled: false });
        await get().fetchAccounts(true);
    },
    login: async (id) => {
        await call({ action: 'login', id });
    },
    addProfile: async (provider, label) => {
        await call({ action: 'add', provider, label });
        await get().fetchAccounts(true);
    },
}));

export const nativeServiceName = (provider: NativeProvider) => (provider === 'claude' ? 'Claude Code' : 'Codex');

/** Status curto de uma conta, no mesmo vocabulário do Painel antigo. */
export function nativeAccountStatus(account: NativeAccount): string {
    if (account.running) return 'Em uso';
    if (!account.connected) return 'Login necessário';
    if (account.five_hour?.remaining_percent === 0 || account.weekly?.remaining_percent === 0) return 'Cota esgotada';
    if (account.active) return 'Conta ativa';
    return 'Conectada';
}
