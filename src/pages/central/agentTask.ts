// Funções puras do painel de agentes da Central (testadas em __tests__/agentTask.test.ts).

/** Mesmo caminho, independente de barra final e (no Windows) de maiúsculas. */
export function samePath(a: string, b: string): boolean {
    const norm = (p: string) => {
        const s = p.replace(/[\\/]+$/, '').replace(/\\/g, '/');
        return /^[a-zA-Z]:\//.test(s) ? s.toLowerCase() : s;
    };
    return norm(a) === norm(b);
}

export function titleFrom(text: string): string {
    const line = text.split('\n').find(l => l.trim())?.trim() ?? '';
    return line.length > 80 ? `${line.slice(0, 79)}…` : line;
}

export type Provider = 'claude' | 'codex';
export type Mode = 'single' | 'compare' | 'team' | 'split';

export interface AgentSlot {
    provider: Provider;
    model: string;
    /** Só na equipe: papel de revisão. */
    role?: 'reviewer' | 'qa';
}

export const LETTERS = ['A', 'B', 'C', 'D'];

export const nativeCommand = (s: AgentSlot) => `native:${s.provider}:${s.model.trim()}`;

/** Monta o pedido para a orquestração conforme o modo (testado em __tests__/agentTask.test.ts). */
export function buildRequest(mode: Mode, projectId: string, brief: string, slots: AgentSlot[], parts?: number): Record<string, unknown> {
    const base = { projectId, title: titleFrom(brief), brief: brief.trim(), actor: 'central' };
    if (mode === 'compare') {
        return {
            ...base,
            action: 'create_comparison',
            start: true,
            candidates: slots.map((s, i) => ({ label: `${LETTERS[i]} · ${s.provider}/${s.model.trim()}`, executorCommand: nativeCommand(s) })),
        };
    }
    if (mode === 'team') {
        return {
            ...base,
            action: 'create_team',
            start: true,
            autoHandoff: true,
            roles: slots.map((s, i) => ({
                role: i === 0 ? 'dev' : s.role ?? 'reviewer',
                label: i === 0 ? `Dev · ${s.provider}` : `${s.role === 'qa' ? 'QA' : 'Revisor'} · ${s.provider}`,
                executorCommand: nativeCommand(s),
            })),
        };
    }
    if (mode === 'split') {
        // O primeiro agente também planeja; as partes vão para os agentes em rodízio.
        return {
            ...base,
            action: 'create_split',
            planner: nativeCommand(slots[0]),
            workers: slots.map(nativeCommand),
            maxParts: Math.min(6, Math.max(2, parts ?? slots.length)),
            autoIntegrate: true,
            start: true,
        };
    }
    return { ...base, action: 'create_task', executorCommand: nativeCommand(slots[0]) };
}

