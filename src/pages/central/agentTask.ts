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
