/**
 * Script de asserções do Gerador de UI (roda com `npx tsx`).
 */
import {
    loadUiVersions,
    saveUiVersions,
    pickDefaultModel,
    makeVersionTitle,
    UI_VERSIONS_KEY,
    UI_VERSIONS_MAX,
    type UiVersion,
} from '../uiGeneratorStore';

let passed = 0;
let failed = 0;
function test(description: string, fn: () => void): void {
    try {
        fn();
        passed++;
        console.log(`  ok  ${description}`);
    } catch (e) {
        failed++;
        console.error(`  FAIL ${description}\n       ${e}`);
    }
}
function assert(cond: unknown, msg: string): void {
    if (!cond) throw new Error(msg);
}

class MemoryStorage {
    data = new Map<string, string>();
    limit = Infinity;
    getItem(k: string) { return this.data.get(k) ?? null; }
    setItem(k: string, v: string) {
        if (v.length > this.limit) throw new Error('QuotaExceededError');
        this.data.set(k, v);
    }
}

const v = (i: number, html = '<html></html>'): UiVersion => ({
    id: String(i), title: `t${i}`, prompt: 'p', model: 'm', html, createdAt: i,
});

test('salva e carrega versões', () => {
    const s = new MemoryStorage();
    saveUiVersions([v(1), v(2)], s);
    const out = loadUiVersions(s);
    assert(out.length === 2 && out[0].id === '1', 'deveria ler as duas versões');
});

test('limita a quantidade de versões', () => {
    const s = new MemoryStorage();
    saveUiVersions(Array.from({ length: UI_VERSIONS_MAX + 5 }, (_, i) => v(i)), s);
    assert(loadUiVersions(s).length === UI_VERSIONS_MAX, 'deveria cortar no máximo');
});

test('descarta as mais antigas quando a cota estoura', () => {
    const s = new MemoryStorage();
    const big = 'x'.repeat(1000);
    s.limit = JSON.stringify([v(1, big), v(2, big)]).length;
    saveUiVersions([v(1, big), v(2, big), v(3, big)], s);
    const out = loadUiVersions(s);
    assert(out.length === 2 && out[0].id === '1', 'deveria manter as duas mais novas');
});

test('ignora dados corrompidos', () => {
    const s = new MemoryStorage();
    s.setItem(UI_VERSIONS_KEY, '{nada');
    assert(loadUiVersions(s).length === 0, 'JSON inválido vira lista vazia');
    s.setItem(UI_VERSIONS_KEY, JSON.stringify([{ id: 1 }, v(5)]));
    assert(loadUiVersions(s).length === 1, 'itens inválidos são filtrados');
    assert(loadUiVersions(null).length === 0, 'sem storage vira lista vazia');
});

test('escolhe um modelo de texto forte por padrão', () => {
    assert(pickDefaultModel(['gemini-3-pro-image', 'gemini-3-flash', 'claude-sonnet-4-6']) === 'claude-sonnet-4-6', 'prefere Sonnet');
    assert(pickDefaultModel(['gemini-3-pro-image', 'gemini-3-pro-high']) === 'gemini-3-pro-high', 'pula modelos de imagem');
    assert(pickDefaultModel(['foo']) === 'foo', 'cai no primeiro');
    assert(pickDefaultModel([]) === '', 'lista vazia');
});

test('gera título curto', () => {
    assert(makeVersionTitle('  landing\n page ') === 'landing page', 'compacta espaços');
    assert(makeVersionTitle('a'.repeat(100)).length === 60, 'corta em 60');
    assert(makeVersionTitle('') === 'Sem título', 'vazio');
});

console.log(`\n${passed} passed, ${failed} failed`);
if (failed > 0) throw new Error(`${failed} teste(s) falharam`);
