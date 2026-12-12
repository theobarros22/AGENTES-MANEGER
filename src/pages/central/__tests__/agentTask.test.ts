/**
 * Asserções das funções puras do painel de agentes da Central (roda com `npx tsx`).
 */
import { samePath, titleFrom } from '../agentTask';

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

if (failed > 0) throw new Error(`${failed} teste(s) falharam`);
