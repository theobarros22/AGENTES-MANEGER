/** Persistência local das versões do Gerador de UI (sem dependências de React). */

export interface UiVersion {
    id: string;
    title: string;
    prompt: string;
    model: string;
    html: string;
    notes?: string;
    parentId?: string;
    createdAt: number;
}

export const UI_VERSIONS_KEY = 'agentes_ui_generator_versions';
/** Mantém só as versões mais recentes para não estourar o localStorage. */
export const UI_VERSIONS_MAX = 20;

type StorageLike = Pick<Storage, 'getItem' | 'setItem'>;

function defaultStorage(): StorageLike | null {
    try {
        return typeof localStorage !== 'undefined' ? localStorage : null;
    } catch {
        return null;
    }
}

function isVersion(value: unknown): value is UiVersion {
    const v = value as UiVersion;
    return !!v && typeof v.id === 'string' && typeof v.html === 'string' && typeof v.createdAt === 'number';
}

export function loadUiVersions(storage: StorageLike | null = defaultStorage()): UiVersion[] {
    if (!storage) return [];
    try {
        const parsed = JSON.parse(storage.getItem(UI_VERSIONS_KEY) || '[]');
        return Array.isArray(parsed) ? parsed.filter(isVersion).slice(0, UI_VERSIONS_MAX) : [];
    } catch {
        return [];
    }
}

export function saveUiVersions(versions: UiVersion[], storage: StorageLike | null = defaultStorage()): void {
    if (!storage) return;
    let kept = versions.slice(0, UI_VERSIONS_MAX);
    // Se a cota do armazenamento estourar, descarta as mais antigas até caber.
    while (kept.length > 0) {
        try {
            storage.setItem(UI_VERSIONS_KEY, JSON.stringify(kept));
            return;
        } catch {
            kept = kept.slice(0, kept.length - 1);
        }
    }
    try {
        storage.setItem(UI_VERSIONS_KEY, '[]');
    } catch {
        /* sem espaço: ignora */
    }
}

/** Prefere modelos fortes em código; cai no primeiro da lista. */
export function pickDefaultModel(ids: string[]): string {
    const patterns = [/claude.*sonnet/i, /claude.*opus/i, /gemini.*pro/i, /gpt/i, /gemini/i];
    for (const p of patterns) {
        const hit = ids.find(id => p.test(id) && !/image|imagen|tts|embed/i.test(id));
        if (hit) return hit;
    }
    return ids[0] ?? '';
}

export function makeVersionTitle(prompt: string, max = 60): string {
    const oneLine = prompt.trim().replace(/\s+/g, ' ');
    if (!oneLine) return 'Sem título';
    return oneLine.length > max ? `${oneLine.slice(0, max - 1)}…` : oneLine;
}
