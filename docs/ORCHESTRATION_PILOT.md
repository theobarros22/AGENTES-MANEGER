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

As chamadas são `{"action": ..., ...}`. As ações são `list`, `get_task`, `create_project`, `create_task`, `start`, `deliver`, `retry`, `decide` e `integrate`, mais `create_comparison`, `start_comparison`, `get_comparison` e `pick_winner` de [Comparar agentes](#comparar-agentes) e `create_team`, `get_team`, `retry_role` e `answer_question` de [Equipes](#equipes).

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

## Comparar agentes

O mesmo pedido vai para 2 a 4 agentes. Cada agente é uma tarefa comum do piloto, com worktree e branch próprios a partir do mesmo SHA base, entrega por commit e verificação no checkout limpo do SHA entregue. A comparação só agrupa as tarefas e registra o vencedor. Fica na aba "Comparar agentes" da página Orquestração (código em `orchestration/compare.rs` e `src/pages/orchestration/CompareAgents.tsx`).

| Ação | Campos | O que faz |
|---|---|---|
| `create_comparison` | `projectId`, `title`, `brief`, `candidates: [{label, executorCommand}]`, `start` | Cria uma tarefa por agente. `executorCommand` vazio usa o executor do projeto; `"external"` espera a entrega manual. Com `start: true`, inicia todos |
| `start_comparison` | `comparisonId` | Inicia os agentes ainda na fila. Repetir não cria nada novo |
| `get_comparison` | `comparisonId` | Agentes lado a lado: etapa, diff, verificação medida, log, métricas (arquivos, +/−, tentativas, duração) e arquivos alterados por mais de um agente |
| `pick_winner` | `comparisonId`, `taskId`, `sha`, `actor`, `note` | Aprova o SHA do vencedor e descarta os outros agentes abertos |

O executor de teste recebe também `ORQ_CANDIDATE` com o nome do agente.

Regras que os testes cobrem:

- Só vence um agente em revisão cuja verificação passou no mesmo SHA entregue, com o branch ainda nesse SHA. O relato do agente não conta.
- Um agente de comparação não pode ser aprovado com `decide`; a aprovação passa pela escolha do vencedor. Pedir ajustes continua possível.
- A escolha é idempotente (chave padrão comparação + tarefa + SHA). Três escolhas iguais, inclusive em paralelo, geram uma decisão e um descarte por agente.
- Com vencedor escolhido, outro agente não pode vencer. Agentes descartados não recebem entrega nem nova tentativa, e um executor que termine depois do descarte não move a tarefa.
- Se o vencedor receber nova entrega, a comparação fica em "Vencedor mudou de SHA" e a integração do SHA antigo é recusada. O mesmo agente pode ser escolhido de novo depois da nova verificação.
- A integração segue o caminho normal do piloto, presa ao SHA aprovado.

Estados da comparação: `queued`, `running`, `awaiting_choice`, `no_eligible`, `winner_chosen`, `winner_changed`, `integrated`.

## Equipes

Um pedido passa de agente em agente dentro de uma única tarefa. O primeiro papel é sempre o implementador (dev); depois vêm de 1 a 3 papéis de revisão (`reviewer` ou `qa`). Fica na aba "Equipes" da página Orquestração (código em `orchestration/team.rs` e `src/pages/orchestration/Teams.tsx`).

1. O implementador trabalha na worktree da tarefa e entrega um commit, como em qualquer tarefa do piloto.
2. A verificação do projeto roda no checkout limpo do SHA entregue. Se falhar, volta para correção.
3. Com a verificação aprovada, a tarefa vai para "Revisão da equipe". Cada papel recebe o **mesmo SHA**, um depois do outro, num checkout próprio, limpo, destacado e só leitura, e dá um parecer:
   - `approve`: o próximo papel recebe o SHA. Depois do último, a tarefa fica "Em revisão" para você.
   - `request_changes`: a tarefa volta para correção com as observações. Com `autoHandoff` (padrão), a próxima tentativa do implementador começa sozinha, ainda limitada por `maxAttempts`. O motivo chega ao implementador em `ORQ_FEEDBACK` (ou no prompt do agente nativo).
   - `ask_user`: a tarefa fica "Aguardando sua resposta" com um cartão de pergunta. Depois da resposta, o mesmo papel roda de novo no mesmo SHA, com a resposta.
4. A aprovação final continua sendo a sua (`decide`), presa ao SHA testado, e é recusada se algum papel não aprovou esse mesmo SHA. Uma nova entrega invalida os pareceres do SHA anterior.

| Ação | Campos | O que faz |
|---|---|---|
| `create_team` | `projectId`, `title`, `brief`, `roles: [{role, label, executorCommand}]`, `autoHandoff`, `start` | Cria a equipe e a tarefa compartilhada. `executorCommand` do implementador vazio usa o do projeto; `external` espera a entrega manual. Revisores precisam de comando ou `native:<serviço>:<modelo>` |
| `get_team` | `teamId` | Tarefa, cadeia de papéis com o estado de cada um para o SHA atual, quem está com o trabalho (`holder`) e pareceres com log |
| `retry_role` | `taskId` | Repete o primeiro papel que ainda não aprovou o SHA atual (depois de erro ou reinício) |
| `answer_question` | `taskId`, `questionId`, `answer` | Responde o cartão de pergunta. Repetir a mesma resposta é idempotente; outra resposta é recusada |

### Cartões de pergunta (ask_user)

Qualquer tarefa, não só de equipe, pode parar com uma pergunta. As perguntas abertas aparecem no topo da página Orquestração e no detalhe da tarefa. O `list` devolve `questions` com as abertas.

- Implementador de teste: grava em `ORQ_HANDOFF` um JSON `{"question": "...", "options": ["a", "b"]}` e sai sem commit. A resposta chega em `ORQ_ANSWERS` na mesma tentativa (a pergunta não gasta tentativa).
- Agente nativo: termina sem editar, com as linhas `PERGUNTA: ...` e `OPCOES: a | b`. A resposta entra no prompt.
- Papel de revisão: `{"verdict": "ask_user", "question": "...", "options": [...]}`.

### Contrato dos papéis de revisão

O papel roda no checkout limpo do SHA, com `ORQ_ROLE`, `ORQ_ROLE_LABEL`, `ORQ_TESTED_SHA`, `ORQ_BRIEF`, `ORQ_DIFF_FILE`, `ORQ_ANSWERS`, `ORQ_EVIDENCE_DIR` e `ORQ_VERDICT`. O parecer é o JSON gravado em `ORQ_VERDICT` (`{"verdict": "approve" | "request_changes" | "ask_user", "notes": "..."}`). Sem esse arquivo, código 0 conta como aprovação e outro código como pedido de ajustes, o que deixa qualquer comando de teste servir de QA. Se o papel alterar uma fonte versionada, o parecer é descartado como "sem parecer" e o papel pode ser repetido.

Um agente nativo como revisor (`native:claude:<modelo>` ou `native:codex:<modelo>`) roda pelo supervisor da PR #5 sem permissão de edição (`edits: false`), recebe o pedido e o diff no prompt e termina com `VEREDITO: APROVAR` ou `VEREDITO: AJUSTES`. Continua valendo uma conta ativa por serviço, sem rotação.

Regras que os testes cobrem:

- Revisor pede ajustes, o trabalho volta sozinho ao implementador com as observações, e a nova entrega passa de novo pela verificação e por todos os papéis.
- Pergunta do implementador e do QA: a resposta retoma o mesmo papel, na mesma tentativa ou no mesmo SHA. Responder duas vezes igual não repete nada.
- A aprovação final é recusada enquanto um papel não aprovou o SHA.
- Revisor que edita arquivos no checkout fica sem parecer, a worktree e o SHA do implementador não mudam, e "Repetir papel" roda de novo.
- Reinício durante a revisão marca o papel em execução como sem parecer.
- Implementador e revisor nativos (simulados): pergunta, resposta no prompt, revisor sem edição e em checkout próprio.

## Pausa por cota

Quando a conta ativa do serviço do agente (Claude Code ou Codex) esgota a cota, a tarefa vai para **Pausada por cota** (`quota_paused`) em vez de gastar a tentativa. Vale para tarefas comuns, Comparar agentes, Equipes (implementador e revisores) e pedidos da Central. O supervisor **nunca** troca de conta sozinho. Código em `orchestration/quota.rs`, cartões em `src/pages/orchestration/QuotaPauses.tsx`.

O ponto de retomada (`task.quotaPauses[]`) guarda: serviço, conta que esgotou, tentativa, papel, SHA em revisão, HEAD do branch, conversa do agente (`sessionId`) e o horário de renovação informado pelo CLI (`rate_limit_event.resetsAt` no Claude Code; `resets_in_seconds` ou "try again in …" no Codex). Edições não commitadas ficam na worktree da tarefa.

| Como retoma | O que acontece |
|---|---|
| Sozinha | Passado o horário de renovação (+1 min), e só se **a mesma conta** continua ativa, a mesma tentativa roda de novo continuando a conversa (`--resume`). Sem horário informado, verifica a cada `recheckMinutes` (padrão 30), dobrando até 6 h se a cota ainda não voltou |
| Conta ativa mudou | Não retoma sozinha; o cartão avisa e espera o clique |
| "Retomar agora" | Retoma na conta ativa do serviço. Em outra conta a conversa recomeça a partir dos arquivos da worktree |
| "Ativar esta conta e retomar" | O clique da pessoa ativa a conta escolhida (uma ativa por serviço) e retoma |
| Reserva por chave de API | Opcional, por serviço, só se a pessoa ligar e cadastrar a chave paga. A tarefa não pausa: continua na mesma tentativa pela chave (`ANTHROPIC_API_KEY` / `CODEX_API_KEY`, home própria, endpoint oficial). A chave fica cifrada com a chave do app e só chega ao processo do CLI pelo stdin do worker |

| Ação | Campos |
|---|---|
| `resume_quota` | `taskId`, `profileId` (opcional, ativa essa conta), `useApiKey` (opcional) |
| `check_quota` | — (o app roda sozinho a cada 20 s) |
| `get_quota_policy` / `set_quota_policy` | `recheckMinutes`, `service`, `apiReserve`, `apiKey`, `clearKey`. A chave nunca é devolvida |

Avisos: `list.notices` (últimos 100) e `set_notice_hook` recebem `quota_paused`, `quota_resumed` e `quota_fallback` com `{kind, taskId, title, service, account, resetsAt, message, at}`. O motivo da pausa começa com `native::QUOTA_MARK` ("Limite de uso da assinatura") e o da retomada com "Retomada após a cota".

Executores simulados: o implementador grava em `ORQ_HANDOFF` `{"quotaExhausted": true, "service", "account", "resetsAt"}`; o revisor grava em `ORQ_VERDICT` `{"verdict": "quota_exhausted", ...}`. Na retomada recebem `ORQ_RESUME_MODE` (`same_account`, `account:<nome>` ou `api_key`).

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
ORQ_URL=http://127.0.0.1:8045 ORQ_ADMIN_KEY=troque-esta-senha scripts/compare-agents-demo.sh
ORQ_URL=http://127.0.0.1:8045 ORQ_ADMIN_KEY=troque-esta-senha scripts/team-demo.sh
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
| Comparação com 3 agentes, um deles com teste falho e relato positivo (12/12) | O agente falho não pode vencer; o vencedor fica aprovado no SHA testado, os outros dois descartados uma vez, integração concluída |
| Vencedor recebe nova entrega depois da escolha (12/12) | Comparação em "Vencedor mudou de SHA", integração do SHA antigo recusada, nova escolha no novo SHA |

## Ainda depende de validação ou da PR #5

- **Executor real.** Feito: `executorCommand: "native:<claude|codex>:<modelo>"` (no projeto ou por tarefa) roda o agente pelo supervisor da PR #5 com `cwd` na worktree, faz o commit das edições e registra a entrega (`orchestration/native.rs`, teste `native_executor_commits_agent_edits_and_stops_on_quota`). Falta validar com os CLIs reais no Windows.
- **Quota e identidade de perfil** (plano §8 e §9 item 6). Ficam para depois da PR #5.
- **Windows.** A execução usa `cmd /C` e `taskkill`, e caminhos sem o prefixo `\\?\`. Os testes de aceite rodam só em Linux/macOS. Ainda falta rodar a demonstração em Windows real.
- **Reconciliação** (plano §9 item 5). Hoje marca o vínculo como incerto. Reidentificar a sessão nativa depende do supervisor da PR #5.
- **Métricas do piloto** (plano §9 item 7). Ainda não implementadas.

## Ponto de retomada

1. Revisar e integrar este piloto. Depois, integrar a PR #5 (ordem sugerida em `docs/PLANO_DE_ACAO.md`).
2. ~~Acrescentar o executor "native"~~ feito; a Central usa esse executor em "Pedir ao agente" (docs/CENTRAL.md).
3. Rodar `scripts/orchestration-pilot-demo.sh` em Windows e com um repositório real do usuário, com um comando de verificação de verdade.
4. Implementar o estado `quota` e as métricas do §9.
5. Comparar agentes com executores reais: cada agente da comparação recebe um perfil do supervisor nativo (PR #5) em vez de um comando de teste. Sem rotação de assinaturas para contornar limites.
6. ~~"Equipes" com papéis~~ feito (implementador → revisor/QA, cartões de pergunta). Falta validar com os CLIs reais no Windows, principalmente o Codex em modo só leitura como revisor.
7. Levar os cartões de pergunta para a Central, para responder sem abrir a Orquestração.
