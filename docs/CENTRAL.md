# Central: um lugar só para projetos, conversas, agentes e conexões

Página `/central` (item **Central** no menu). Inspirada na funcionalidade do AgentsRoom
estudada em [AGENTSROOM_ORCHESTRATION_PLAN.md](AGENTSROOM_ORCHESTRATION_PLAN.md), sem copiar
marca, textos ou visual.

## Plano curto

| Fase | O que entra | Estado |
|------|-------------|--------|
| 1 | Tela inicial com pedido livre, projetos de código (pasta local, busca de repositórios, clonar do GitHub), conversas com os modelos do gateway (contexto do projeto, tokens e tempo por resposta), login no GitHub (device flow, gh CLI ou token) com token cifrado, atalhos para as outras ferramentas | **esta PR** |
| 2 | "Pedir ao agente" de verdade: a conversa vira tarefa do piloto de orquestração (PR #10) e roda no executor nativo (PR #5) numa worktree do projeto; resposta com diff e revisão presa ao SHA | depois de #5 e #10 |
| 3 | Respostas em streaming, markdown e blocos de código com copiar; anexar arquivos do projeto à conversa | depois |
| 4 | Agentes programados e acionados (horário, webhook), paleta Ctrl+K (`@` agentes, `#` tarefas, `/` arquivos), perguntas estruturadas do agente como cartões | depois |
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

## Ordem de mesclagem sugerida

Esta PR parte da `main` e não depende das outras. Conflitos esperados são só de linhas vizinhas
em `App.tsx`, `Navbar.tsx`, `request.ts`, `proxy/server.rs`, `lib.rs`, `modules/mod.rs` e nos
locales (`nav.*`), resolvidos mantendo os dois lados.

1. #6 → #7 (correções e i18n/menu; #7 troca imports por `lazy()`, então a rota da Central vira `lazy()` também)
2. #11 (tema escuro: as cores daqui são cinza/azul, que o #11 remapeia)
3. **esta PR**
4. #5, #10, #12 em qualquer ordem: os atalhos acendem sozinhos
5. Fase 2 da Central sobre #5 + #10

## Verificação feita

- `cargo test --lib central` (4 testes: remotos git, validação de entrada, montagem das mensagens, armazenamento e bloqueio de caminho).
- `tsc --noEmit` sem erros.
- Servidor headless real + `vite`: `/api/central` exige autenticação (401 sem chave); projeto adicionado
  e varrido num repositório de teste (credencial do remoto ocultada); conversa enviada ao gateway
  devolve o erro do pool vazio e fica no histórico; ID de conversa com `../` é recusado.
- Não testado aqui: chamadas reais ao GitHub (a rede da nuvem não deixa o cliente HTTP do app
  sair) e resposta real de modelo (pool vazio). Testar no Windows.
