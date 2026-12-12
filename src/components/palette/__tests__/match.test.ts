/**
 * Busca rápida (Ctrl+K): pontuação e filtros por prefixo (roda com `npx tsx`).
 */
import { PaletteItem, search } from '../match';

let failed = 0;
const check = (name: string, ok: boolean) => {
    if (!ok) {
        failed++;
        console.error(`✗ ${name}`);
    } else {
        console.log(`✓ ${name}`);
    }
};

const items: PaletteItem[] = [
    { kind: 'page', id: '/settings', title: 'Configurações', to: '/settings' },
    { kind: 'project', id: 'p1', title: 'agentes-maneger', subtitle: 'C:\\code\\agentes-maneger', to: '/?v=project&p=p1' },
    { kind: 'project', id: 'p2', title: 'loja', subtitle: 'J:\\trabalho\\loja', to: '/?v=project&p=p2' },
    { kind: 'task', id: 't1', title: 'Corrigir login da loja', subtitle: 'Rodando · loja', to: '/?v=project&p=p2', boost: 3 },
    { kind: 'chat', id: 'c1', title: 'Dúvida sobre login', to: '/?v=chat&c=c1' },
];

const ids = (q: string) => search(items, q).map(i => i.id);
check('acentos não atrapalham', ids('configuracoes')[0] === '/settings');
check('começo do título vem primeiro', ids('loja')[0] === 'p2');
check('busca no caminho', ids('trabalho').includes('p2'));
check('letras em ordem também acham', ids('agmng').includes('p1'));
check('prefixo @ só projetos', search(items, '@lo').every(i => i.kind === 'project'));
check('prefixo # só tarefas', ids('#login').join() === 't1');
check('prefixo > só conversas', ids('>login').join() === 'c1');
check('sem busca, tarefa rodando aparece primeiro', ids('')[0] === 't1');
check('nada encontrado', ids('zzzz').length === 0);

if (failed > 0) throw new Error(`${failed} teste(s) falharam`);
