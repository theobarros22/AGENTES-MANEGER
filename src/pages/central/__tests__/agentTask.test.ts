/**
 * Asserções das funções puras do painel de agentes da Central (roda com `npx tsx`).
 */
import { buildRequest, samePath, titleFrom } from '../agentTask';

let failed = 0;
const check = (name: string, ok: boolean) => {
    if (!ok) {
        failed++;
        console.error(`✗ ${name}`);
    } else {
        console.log(`✓ ${name}`);
    }
};

check('mesmo caminho com barra final', samePath('/home/u/app/', '/home/u/app'));
check('Windows ignora maiúsculas e barras', samePath('C:\\Users\\Theo\\App', 'c:/users/theo/app/'));
check('Linux diferencia maiúsculas', !samePath('/home/u/App', '/home/u/app'));
check('caminhos diferentes', !samePath('/a/b', '/a/bc'));
check('título é a primeira linha não vazia', titleFrom('\n  Corrigir login \nresto') === 'Corrigir login');
check('título longo é cortado', titleFrom('x'.repeat(100)).length === 80);

const claude = { provider: 'claude' as const, model: 'sonnet' };
const codex = { provider: 'codex' as const, model: ' gpt-5-codex ' };
const single = buildRequest('single', 'p1', 'Arrumar login\ndetalhes', [claude]);
check('um agente cria tarefa nativa', single.action === 'create_task' && single.executorCommand === 'native:claude:sonnet' && single.title === 'Arrumar login');
const cmp = buildRequest('compare', 'p1', 'x', [claude, codex]) as { action: string; start: boolean; candidates: { label: string; executorCommand: string }[] };
check('comparar cria um candidato por agente', cmp.action === 'create_comparison' && cmp.start && cmp.candidates.length === 2);
check('candidatos têm letra e modelo sem espaços', cmp.candidates[1].label === 'B · codex/gpt-5-codex' && cmp.candidates[1].executorCommand === 'native:codex:gpt-5-codex');
const team = buildRequest('team', 'p1', 'x', [claude, { ...codex, role: 'qa' }, { ...claude }]) as { action: string; autoHandoff: boolean; roles: { role: string }[] };
check('equipe: primeiro programa, depois QA e revisor', team.action === 'create_team' && team.autoHandoff && team.roles.map(r => r.role).join(',') === 'dev,qa,reviewer');
const split = buildRequest('split', 'p1', 'x', [claude, codex], 4) as { action: string; planner: string; workers: string[]; maxParts: number };
check('dividir: primeiro agente planeja, todos trabalham', split.action === 'create_split' && split.planner === 'native:claude:sonnet' && split.workers.length === 2 && split.maxParts === 4);
check('dividir: no mínimo 2 partes', (buildRequest('split', 'p1', 'x', [claude], 1) as { maxParts: number }).maxParts === 2);

if (failed > 0) throw new Error(`${failed} teste(s) falharam`);
