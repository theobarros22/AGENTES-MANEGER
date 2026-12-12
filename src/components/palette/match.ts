export type PaletteKind = 'page' | 'project' | 'chat' | 'task';

export interface PaletteItem {
    kind: PaletteKind;
    id: string;
    title: string;
    subtitle?: string;
    to: string;
    /** Mais alto aparece primeiro quando a busca empata (ex.: tarefa rodando). */
    boost?: number;
}

const fold = (s: string) => s.normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase();

/** Pontua um item: começo do título > palavra do título > em qualquer lugar > letras em ordem. */
export function score(item: PaletteItem, query: string): number {
    const q = fold(query.trim());
    if (!q) return 1 + (item.boost ?? 0);
    const title = fold(item.title);
    const all = `${title} ${fold(item.subtitle ?? '')}`;
    let base = 0;
    if (title.startsWith(q)) base = 100;
    else if (title.split(/[\s/._-]+/).some(w => w.startsWith(q))) base = 80;
    else if (title.includes(q)) base = 60;
    else if (all.includes(q)) base = 40;
    else {
        let i = 0;
        for (const ch of all) if (ch === q[i]) i++;
        if (i < q.length) return 0;
        base = 10;
    }
    return base + (item.boost ?? 0);
}

const PREFIX: Record<string, PaletteKind> = { '/': 'page', '@': 'project', '#': 'task', '>': 'chat' };

/** Filtra e ordena; prefixo opcional limita o tipo (/ páginas, @ projetos, # tarefas, > conversas). */
export function search(items: PaletteItem[], raw: string, limit = 40): PaletteItem[] {
    let query = raw;
    let only: PaletteKind | null = null;
    const first = raw.trimStart()[0];
    if (first && PREFIX[first]) {
        only = PREFIX[first];
        query = raw.trimStart().slice(1);
    }
    return items
        .filter(i => !only || i.kind === only)
        .map(i => ({ i, s: score(i, query) }))
        .filter(x => x.s > 0)
        .sort((a, b) => b.s - a.s)
        .slice(0, limit)
        .map(x => x.i);
}
