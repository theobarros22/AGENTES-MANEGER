# Central: um lugar só para projetos, conversas, agentes e conexões

Tela inicial do app (`/`, primeiro item **Central** no menu; `/central` continua funcionando). O Painel de contas foi para `/dashboard`. Inspirada na funcionalidade do AgentsRoom
estudada em [AGENTSROOM_ORCHESTRATION_PLAN.md](AGENTSROOM_ORCHESTRATION_PLAN.md), sem copiar
marca, textos ou visual.

## Plano curto

| Fase | O que entra | Estado |
|------|-------------|--------|
| 1 | Tela inicial com pedido livre, projetos de código (pasta local, busca de repositórios, clonar do GitHub), conversas com os modelos do gateway (contexto do projeto, tokens e tempo por resposta), login no GitHub (device flow, gh CLI ou token) com token cifrado, atalhos para as outras ferramentas | feita (PR #14) |
| 2 | "Pedir ao agente" de verdade: a conversa vira tarefa do piloto de orquestração (PR #10) e roda no executor nativo (PR #5) numa worktree do projeto; resposta com diff e revisão presa ao SHA | **feita** (ver "Pedir ao agente") |
| 3 | Central como tela inicial; **Todos os projetos** (encontrar no computador, navegar por qualquer unidade, status de cada projeto); página do projeto com **Um agente / Comparar / Equipe**; cartões de pergunta; busca rápida **Ctrl+K** | **feita** (ver "Fase 3") |
| 3b | Modo **Dividir**: um planejador quebra a tarefa, cada agente faz uma parte na sua worktree, as partes são integradas num branch e testadas juntas | **feita** (ver "Dividir") |
| 4 | Respostas em streaming, markdown e blocos de código com copiar; anexar arquivos do projeto à conversa; agentes programados (horário, webhook) | depois |
| 5 | Outras conexões com login próprio (GitLab, Linear, Slack…) no mesmo cofre cifrado | quando houver uso |

## Como funciona

- Backend: `src-tauri/src/modules/central/` (`store.rs`, `projects.rs`, `chat.rs`, `github.rs`).
  Contrato por ação, igual ao do piloto: comando Tauri `central_command` e `POST /api/central`
  (rota de administração, exige a senha/chave de admin), corpo `{ "action": "...", ... }`.
- Dados ficam em `<pasta de dados>/central/`: `state.json` (conexões e projetos) e
  `conversations/<id>.json`. O token do GitHub é cifrado com `utils::crypto::encrypt_string`
  (AES-256-GCM, mesma chave das credenciais das contas); a API nunca devolve o token.
- Conversas chamam o gateway local (`/v1/chat/completions`) com a chave do proxy, como o
  Gerador de UI. O proxy precisa estar em execução. Com projeto, o modelo recebe nome, branch,
  arquivos da raiz e trechos de `AGENTS.md`/`CLAUDE.md`/`README.md` (arquivos `.env*` ficam de fora).
  Nesta fase o modelo **não** executa comandos nem edita arquivos.
- Ferramentas das outras PRs aparecem sozinhas quando a página existe no build
  (`src/pages/central/modules.ts` detecta `NativeAgents.tsx`, `Orchestration.tsx`, `UiGenerator.tsx`).

### Ações

`overview`, `github_set_client_id`, `github_device_start`, `github_device_poll`,
`github_device_cancel`, `github_import_gh`, `github_save_token`, `github_logout`, `github_repos`,
`github_clone`, `project_add`, `project_remove`, `projects_scan`, `conversation_list`,
`conversation_get`, `conversation_send`, `conversation_delete`.

## Login no GitHub

1. **Pelo navegador (device flow)**: crie um OAuth App seu em
   *GitHub → Settings → Developer settings → OAuth Apps*, marque **Enable Device Flow** e cole o
   Client ID na aba Conexões. O app abre `github.com/login/device` e copia o código. Escopos
   pedidos: `repo read:user read:org workflow`. Não usamos o Client ID de outro aplicativo.
2. **gh CLI**: se `gh auth login` já foi feito no computador, o botão importa o token (`gh auth token`).
3. **Token pessoal**: cole um token fine-grained.

"Desconectar" apaga o token local; para revogar no GitHub, use a página do OAuth App ou do token.
Ao clonar, o token vai por `GIT_CONFIG_*` no ambiente do `git clone` e não fica gravado no
`.git/config` do repositório.

## Pedir ao agente (fase 2)

Na tela inicial, o seletor **Pedir ao agente** (ou o item **Agentes trabalhando** no menu da Central) manda o pedido para o Claude Code ou o Codex da página Agentes:

1. Na primeira vez em cada repositório, a Central cria o projeto da orquestração e pede o **comando de teste** (roda no checkout limpo de cada entrega).
2. Cria a tarefa com `executorCommand: "native:<claude|codex>:<modelo>"` e a inicia. O supervisor cria a worktree `orq/<tarefa>` a partir do SHA base.
3. O executor nativo (`orchestration/native.rs`) chama `native_agents` (`action: run`, `cwd` = worktree, `edits: true`) e acompanha a execução. Com `edits`, o Claude Code roda com `--permission-mode acceptEdits` (só edições de arquivo ficam pré-aprovadas; comandos seguem as regras normais, sem bypass). O Codex já roda com `workspace-write`.
4. Quando o agente termina, o executor faz o commit das alterações (autor `Agente <serviço>`) e registra a entrega. O teste roda no checkout limpo do SHA; o painel mostra diff, resultado medido, resumo do agente e os botões **Aprovar SHA**, **Pedir ajustes**, **Nova tentativa** e **Confirmar integração**.
5. Se a assinatura chegar ao limite, a tentativa vai para "Em correção" com esse motivo. Nada é passado para outra conta.

Uma tarefa nativa por vez (regra do supervisor da #5). Por tarefa, o executor só pode ser `native:...` ou `external`; comandos de shell continuam sendo configuração do projeto.

## Fase 3: todos os projetos e vários agentes

- **Encontrar no computador** (`projects_discover`) procura repositórios git nas pastas de trabalho comuns da pasta do usuário (Documentos, Projetos, code, source/repos, GitHub, Desktop, `.codex/worktrees`…), até 3 níveis.
- **Navegar pelas unidades** (`drives_list`, `fs_list`) lista as unidades (C:, J:… no Windows; `/`, `/Volumes`, `/mnt`, `/media` fora dele) e as pastas, com marca de git. Dá para adicionar a pasta atual ou **procurar repositórios aqui** com 1 a 5 níveis (`projects_scan` com `depth`). Pastas pesadas (`node_modules`, `target`, `AppData`, `Windows`, `Program Files`…) e ocultas são puladas; a busca para em 25 mil pastas.
- O acesso amplo serve só para **achar e abrir** projetos. Os agentes continuam trabalhando apenas dentro da worktree de cada tarefa.
- Cada projeto mostra branch, último commit, arquivos alterados, tarefas rodando, para revisar e perguntas abertas. Clicar abre a **página do projeto**: perguntas dos agentes (responder ali), pedido com **Um agente**, **Comparar** (2 a 4 agentes na mesma tarefa, você escolhe o SHA vencedor) ou **Equipe** (um programa; revisor e QA olham o mesmo SHA), lista de tarefas com diff e teste, e as conversas do projeto.
- Comparar e Equipe iniciam vários agentes nativos de uma vez, mas o supervisor roda um por vez: o executor nativo espera a vez (trava dentro do app e nova tentativa quando o supervisor responde "ocupado") em vez de falhar.
- **Ctrl+K** (ou Cmd+K) abre a busca rápida em qualquer tela: páginas, projetos, conversas e tarefas. Filtros: `@` projetos, `#` tarefas, `>` conversas, `/` páginas.

Verificação: `cargo test --lib central` (6) e `modules::orchestration` com `--test-threads=1` (16, 6 rodadas seguidas sem falha), `npm test` (22 arquivos), `check:i18n`, `tsc`. Ponta a ponta com servidor headless, `vite` e CLI `claude` simulado: encontrar 4 repositórios numa pasta de usuário de teste, adicionar todos, comparar 3 agentes (os três esperaram a vez e chegaram a "Em revisão" com teste passando), equipe Dev + QA + Revisor com pergunta do QA respondida na página do projeto. Capturas em `/mnt/project-files/central/fase3/`. Falta testar no Windows com unidades reais e os CLIs de verdade.

## Dividir

Na página do projeto, o modo **Dividir** recebe 1 a 4 agentes e o número máximo de partes (2 a 6).

1. O primeiro agente planeja: lê um checkout limpo do SHA base (sem editar; se editar, o plano é recusado) e responde com blocos `PARTE: título` + descrição. Também dá para mandar as partes prontas (`parts`) pela ação `create_split`.
2. Cada parte vira uma tarefa normal (`Parte N`, worktree `orq/<tarefa>`, entrega, teste no checkout limpo do SHA). As partes vão para os agentes em rodízio. Os agentes nativos continuam rodando um por vez.
3. Quando todas as partes passam no teste, o app cria a tarefa **Integração**: uma worktree nova a partir da mesma base, `git merge --no-ff` dos SHAs entregues na ordem das partes, entrega e teste do projeto no resultado junto. Você aprova esse SHA como qualquer outra tarefa.
4. Se duas partes mexerem no mesmo trecho, a integração para em "Bloqueada" dizendo a parte e os arquivos em conflito. Corrija a parte (nova tentativa) e use **Juntar as partes** de novo. Juntar de novo os mesmos SHAs não cria outra integração.

Ações: `create_split`, `get_split`, `plan_split` (planejar de novo depois de um erro), `integrate_split`. `list` devolve `splits`.

Verificação: testes `split_plans_parts_runs_them_and_verifies_the_merged_sha`, `split_stops_on_conflict_and_names_the_part_and_file` e `parses_planner_parts`; ponta a ponta com CLI simulado (3 partes, 2 agentes, integração testada e aguardando revisão). Capturas `11` a `14` em `/mnt/project-files/central/fase3/`.

## Verificação feita

Fase 2: 12 testes Rust (`orchestration`, `native_agents`, `central`), 26 testes Python do supervisor, `npm test` (21 arquivos) e `check:i18n`. Ponta a ponta com servidor headless, Central no navegador e um CLI `claude` simulado: pedido → worktree → edição → commit → teste no checkout limpo → aprovação → pronto para integrar. Falta rodar com o Claude Code/Codex reais no Windows.

Fase 1:

- `cargo test --lib central` (4 testes: remotos git, validação de entrada, montagem das mensagens, armazenamento e bloqueio de caminho).
- `tsc --noEmit` sem erros.
- Servidor headless real + `vite`: `/api/central` exige autenticação (401 sem chave); projeto adicionado
  e varrido num repositório de teste (credencial do remoto ocultada); conversa enviada ao gateway
  devolve o erro do pool vazio e fica no histórico; ID de conversa com `../` é recusado.
- Não testado aqui: chamadas reais ao GitHub (a rede da nuvem não deixa o cliente HTTP do app
  sair) e resposta real de modelo (pool vazio). Testar no Windows.
