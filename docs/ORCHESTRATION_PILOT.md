# Piloto P0 de orquestração

Implementação do piloto descrito nas seções 7 a 9 de [AGENTSROOM_ORCHESTRATION_PLAN.md](AGENTSROOM_ORCHESTRATION_PLAN.md). Uma tarefa por projeto percorre o caminho da fila até a revisão. A execução fica vinculada a uma worktree, a um branch e ao SHA base. A decisão fica vinculada ao commit efetivamente testado.

Fora do escopo, como combinado: editor de equipes, caixa permanente de mensagens, integrações externas, quota e o supervisor de CLIs reais (PR #5).

## Onde está

| Parte | Arquivo |
|---|---|
| Registros (projeto, tarefa, entrega, verificação, decisão, evento) | `src-tauri/src/modules/orchestration/model.rs` |
| Supervisor, transições e idempotência | `src-tauri/src/modules/orchestration/mod.rs` |
| Git e execução de comandos com timeout | `src-tauri/src/modules/orchestration/git.rs` |
| Testes de aceite pela entrada real | `src-tauri/src/modules/orchestration/tests.rs` |
| Entrada Tauri | comando `orchestration_command` (`lib.rs`) |
| Entrada headless | `POST /api/orchestration` (`proxy/server.rs`), mesmo contrato |
| Painel | `src/pages/Orchestration.tsx`, rota `/orchestration`, item "Orquestração" no menu |
| Demonstração reproduzível | `scripts/orchestration-pilot-demo.sh` |

Os dados ficam em `<diretório de dados>/orchestration` (`state.json`, `worktrees/`, `checkouts/`, `evidence/`). A variável `ABV_ORCHESTRATION_DIR` muda esse local para uso headless ou CLI.

## Contrato

As chamadas são `{"action": ..., ...}`. As ações são `list`, `get_task`, `create_project`, `create_task`, `start`, `deliver`, `retry`, `decide` e `integrate`.

| Etapa | O que acontece | Próxima ação no painel |
|---|---|---|
| Fila | Tarefa criada | Iniciar execução |
| Em execução | O supervisor resolve o SHA base, cria `orq/<tarefa>` numa worktree própria e confere o HEAD antes de lançar o executor | Executor externo: Registrar entrega |
| Verificando | A entrega é o commit do HEAD do branch. O supervisor cria um checkout destacado, exclusivo e limpo daquele SHA, roda o comando autorizado do projeto, confere que as fontes versionadas não mudaram e remove o checkout. Guarda SHA testado, código de saída, timeout, duração e log | — |
| Em revisão | O cartão mostra diff, SHA entregue, relato do implementador e o resultado medido | Aprovar SHA, Pedir ajustes, Registrar nova entrega |
| Em correção | Teste falhou ou revisão pediu ajuste. O relato do implementador não altera o resultado | Nova tentativa, Registrar entrega |
| Pronta para integrar | Aprovação explícita de um SHA com verificação aprovada do mesmo SHA | Confirmar integração |
| Integrada | O integrador confirmou o SHA aprovado. O merge no branch base fica com o integrador | — |
| Vínculo a reconciliar | O app reiniciou durante uma execução ou verificação | Nova tentativa, Registrar entrega |
| Bloqueada | Limite de tentativas do projeto atingido (padrão 5) | — |

Regras que os testes cobrem:

- A aprovação exige verificação aprovada com `testedSha` igual ao SHA aprovado. Também exige que o branch ainda esteja nesse SHA.
- Quando o branch muda depois da aprovação, a integração é recusada. A nova entrega gera nova verificação, e a aprovação anterior não vale para o novo SHA.
- Repetir `start`, `retry` (com o mesmo `attempt`), `decide` ou `integrate` devolve `duplicate: true` sem nova transição. Uma chave de idempotência pode ser passada em `idempotencyKey`. Sem ela, a chave padrão é tarefa + SHA + escolha.
- Reentregar um SHA já verificado é recusado.
- Alterações não commitadas na worktree do implementador ficam fora da entrega, e o cartão avisa.

### Executor de teste

Enquanto a PR #5 não estiver na base, o executor é um comando do projeto, executado na worktree da tarefa. Ele recebe `ORQ_TASK_ID`, `ORQ_ATTEMPT`, `ORQ_BRIEF`, `ORQ_BASE_SHA` e `ORQ_HANDOFF`. O executor faz o commit e pode gravar em `ORQ_HANDOFF` um JSON `{"summary", "claimedStatus", "pending"}`. Sem comando, a tarefa usa executor externo e espera `deliver`. A verificação recebe `ORQ_TESTED_SHA` e `ORQ_EVIDENCE_DIR`, a pasta onde os artefatos devem ser gravados.

## Como reproduzir

Testes de aceite (Linux/macOS, precisam de `git` e `sh`):

```bash
cd src-tauri
cargo test --lib -- --test-threads=1 modules::orchestration::tests
```

Demonstração pela entrada headless:

```bash
cd src-tauri && cargo build --bin antigravity-server && cd ..
ABV_DATA_DIR=/tmp/abv ABV_MASTER_KEY=$(openssl rand -hex 32) ABV_WEB_PASSWORD=troque-esta-senha \
  src-tauri/target/debug/antigravity-server --host 127.0.0.1 --port 8045 &
ORQ_URL=http://127.0.0.1:8045 ORQ_ADMIN_KEY=troque-esta-senha scripts/orchestration-pilot-demo.sh
```

O build precisa de uma pasta `dist/` (rode `npm run build` antes ou crie a pasta vazia). Para ver o painel, rode `npm run dev` e abra `http://localhost:1420/orchestration`.

## Resultado em 11/12/2026

| Cenário | Resultado |
|---|---|
| Teste forçado a falhar com relato positivo do implementador | Volta para "Em correção" com código 1 e SHA testado |
| Alteração local não commitada na worktree | Verificação no checkout limpo passa e o cartão avisa sobre a alteração |
| Novo SHA depois da aprovação | Integração recusada, nova verificação e nova decisão exigidas |
| Mesma aprovação enviada 3 vezes, inclusive em paralelo | Uma decisão e uma transição |
| Duas tarefas no mesmo repositório | Worktrees e branches distintos, diffs atribuíveis |
| Reinício durante a verificação | Tarefa em "Vínculo a reconciliar" e verificação marcada como inválida |

## Ainda depende de validação ou da PR #5

- **Executor real.** A PR #5 continua aberta. Quando entrar na base, o caminho é registrar um executor de tipo "native" que chame `native_agents::execute` com `cwd` igual à worktree da tarefa e o perfil escolhido, e registre a entrega ao terminar. O contrato de entrega e verificação não muda.
- **Quota e identidade de perfil** (plano §8 e §9 item 6). Ficam para depois da PR #5.
- **Windows.** A execução usa `cmd /C` e `taskkill`, e caminhos sem o prefixo `\\?\`. Os testes de aceite rodam só em Linux/macOS. Ainda falta rodar a demonstração em Windows real.
- **Reconciliação** (plano §9 item 5). Hoje marca o vínculo como incerto. Reidentificar a sessão nativa depende do supervisor da PR #5.
- **Métricas do piloto** (plano §9 item 7). Ainda não implementadas.

## Ponto de retomada

1. Revisar e integrar este piloto. Depois, integrar a PR #5 (ordem sugerida em `docs/PLANO_DE_ACAO.md`).
2. Acrescentar o executor "native" em `spawn_executor` (`orchestration/mod.rs`), usando o supervisor da PR #5 com `cwd` na worktree.
3. Rodar `scripts/orchestration-pilot-demo.sh` em Windows e com um repositório real do usuário, com um comando de verificação de verdade.
4. Implementar o estado `quota` e as métricas do §9.
