# Plano de ação do AGENTES-MANEGER

_Atualizado em 12/12/2026. Este documento resume o que já foi avaliado e feito no fork, o que está pendente e por onde começar a contribuir. Se algo aqui ficar desatualizado, abra uma PR corrigindo._

## 1. O que é este repositório

O AGENTES-MANEGER é um fork de [lbjlaq/Antigravity-Manager](https://github.com/lbjlaq/Antigravity-Manager) na versão 5.0.6. É um aplicativo desktop (Tauri 2: backend Rust com Axum/Tokio e frontend React 19) que também roda sem interface (headless) em Docker. Ele:

- gerencia contas via OAuth e monitora a cota de cada uma;
- expõe um gateway de API local (porta 8045) que aceita os protocolos OpenAI Chat/Responses, Anthropic Messages e Gemini e converte as chamadas para o provedor de destino.

Além do gateway, o fork já tem uma Central (projetos, conversas e conexões), a seção Agentes (Claude Code e Codex com login oficial), um piloto de orquestração com comparação de agentes e um gerador de interfaces, todos descritos na seção 2.

Tamanho aproximado: 216 mil linhas de Rust e 58 mil de TS/TSX. Dados ficam em `~/.antigravity_tools/` (JSON de configuração e bancos SQLite).

**Licença:** CC BY-NC-SA 4.0. Não é permitido uso comercial, e trabalhos derivados precisam manter a mesma licença.

**Limites do projeto.** Este fork não aceita trabalho para evitar detecção, banimento ou limites de uso dos provedores, nem troca automática entre assinaturas quando uma atinge o limite. Isso inclui imitar o cliente oficial de um provedor, falsificar User-Agent ou impressão digital, girar contas ou IPs para contornar cotas e alterar binários de terceiros. Essas práticas contrariam os termos dos provedores e colocam as contas em risco. PRs nessa direção serão recusadas.

## 2. Estado atual

### Já mesclado no `main`

| PR | O que entrega | Documentação |
| -- | -- | -- |
| [#1](https://github.com/theobarros22/agentes-maneger/pull/1) | Gates de supply chain no CI (`supply-chain.yml`: cargo audit, npm audit, gitleaks), Dependabot e padrões mais seguros no Docker | `.github/workflows/supply-chain.yml`, `docker/` |
| [#2](https://github.com/theobarros22/agentes-maneger/pull/2) | Logs com privacidade por padrão: corpo das requisições desligado, redação de chaves, tokens e e-mails, retenção de 7 dias com expurgo | [docs/log-privacy.md](log-privacy.md) |
| [#3](https://github.com/theobarros22/agentes-maneger/pull/3) | Credenciais OAuth cifradas com chave aleatória no keychain do sistema (ou `ABV_MASTER_KEY` no headless), formato `ag_enc_v3_` e migração com backup | [docs/security-credentials.md](security-credentials.md) |
| [#4](https://github.com/theobarros22/agentes-maneger/pull/4) | Start seguro do gateway: LAN exige autenticação, chave forte e senha própria; senha de admin com hash Argon2id; CORS restrito na LAN; limite de corpo nas rotas de admin | [docs/gateway-security-config.md](gateway-security-config.md) |
| [#6](https://github.com/theobarros22/agentes-maneger/pull/6) | Correções: panic com texto Unicode nos logs do proxy, agrupamento de rate limit de modelos Pro legados, testes instáveis, cota semanal zerada cedo demais, prioridade por série de modelo, logs duplicados no console de debug, lockfile npm e 14 alertas npm high | — |
| [#7](https://github.com/theobarros22/agentes-maneger/pull/7) | Interface: tradução pt-BR completa, menu superior adaptativo, páginas e idiomas sob demanda, tela de erro por rota, `npm test` e `npm run check:i18n` no CI | — |
| [#9](https://github.com/theobarros22/agentes-maneger/pull/9) | Estudo do AgentsRoom e critérios do piloto de orquestração | [docs/AGENTSROOM_ORCHESTRATION_PLAN.md](AGENTSROOM_ORCHESTRATION_PLAN.md) |
| [#11](https://github.com/theobarros22/agentes-maneger/pull/11) | Design system com o unslop: tons escuros por padrão, um único acento, fontes Geist, Painel redesenhado | [docs/DESIGN.md](DESIGN.md) |
| [#14](https://github.com/theobarros22/agentes-maneger/pull/14) | Central (`/central`): projetos locais ou clonados, conversas com os modelos via gateway com contexto do projeto, login no GitHub (OAuth device flow, `gh` ou token cifrado) | [docs/CENTRAL.md](CENTRAL.md) |
| [#5](https://github.com/theobarros22/agentes-maneger/pull/5) | Seção Agentes (`/native-agents`): perfis isolados de Claude Code e Codex com login oficial, tarefas supervisionadas, uma conta ativa por serviço; ao atingir o limite a tarefa para com status `quota` e não troca de conta | [docs/superpowers/native-accounts-status.md](superpowers/native-accounts-status.md) |
| [#10](https://github.com/theobarros22/agentes-maneger/pull/10) | Piloto P0 de orquestração (`/orchestration`): tarefa da fila à revisão, presa à worktree, ao branch e ao SHA testado | [docs/ORCHESTRATION_PILOT.md](ORCHESTRATION_PILOT.md) |
| [#15](https://github.com/theobarros22/agentes-maneger/pull/15) | Comparar agentes: a mesma tarefa em vários executores, o vencedor é a aprovação do SHA testado e os outros são descartados | [docs/ORCHESTRATION_PILOT.md](ORCHESTRATION_PILOT.md) |
| [#12](https://github.com/theobarros22/agentes-maneger/pull/12) | Gerador de UI (`/ui-generator`, inspirado no open-lovable): gera ou clona uma página HTML pelo gateway local, com prévia em iframe | [docs/GERADOR_DE_UI.md](GERADOR_DE_UI.md) |
| [#13](https://github.com/theobarros22/agentes-maneger/pull/13) | REA (engenharia reversa) registrado em `.mcp.json` para os agentes do repositório | [docs/REA.md](REA.md) |

### O que ainda precisa ser validado

As PRs acima foram mescladas em 12/12/2026, nesta ordem: #6, #7, #11, #14, #5, #10, #15, #12 e #13. Na integração, o build do frontend, `npm test` (20 de 20), `npm run check:i18n` e `cargo check --all-targets` passaram, e nenhum teste Rust novo passou a falhar. Ficou pendente:

- testar no Windows a seção Agentes com contas reais, o login no GitHub da Central e o piloto de orquestração;
- testar o Gerador de UI e as conversas da Central com um modelo real (no ambiente de nuvem o pool de contas está vazio);
- o piloto e a comparação de agentes ainda usam executores de teste. O próximo passo é o executor nativo em `spawn_executor`, ligando a orquestração à seção Agentes (detalhes em [docs/ORCHESTRATION_PILOT.md](ORCHESTRATION_PILOT.md)).

### Saúde do CI no `main`

- Passam: Check Rust Code (Linux, Windows, macOS), Build Frontend, Build Tauri App e instaladores.
- Falham: `audit-rust` e `audit-npm` (alertas herdados do upstream; a #6 zera os npm de nível high), `scan-secrets` (18 achados do gitleaks em commits antigos do upstream) e `deploy` (GitHub Pages desativado no fork, é configuração e não bug).
- A suíte Rust completa (`cargo test --lib -- --test-threads=1`) não roda no CI; o CI roda uma lista de módulos críticos. Em 12/12/2026 ela tinha 2.012 testes passando e 22 falhando no `main`, todos herdados (ver D2).

## 3. Próximas tarefas priorizadas

Cada item cabe numa PR própria. Marque na descrição da PR qual item ela resolve (ex.: "Plano de ação, item T3").

### Prioridade alta

| # | Tarefa | Onde | Esforço |
| -- | -- | -- | -- |
| T1 | Validar no Windows o que entrou em 12/12 (seção 2, "O que ainda precisa ser validado") e abrir uma PR por problema encontrado | App desktop | Médio |
| T2 | ~~Tornar os testes do frontend obrigatórios~~: feito junto com esta atualização do plano (sem `continue-on-error`) | `.github/workflows/ci.yml` | Feito |
| T3 | Deixar o CI de supply chain verde: tratar ou documentar cada alerta de `cargo audit` e `npm audit`, e criar uma baseline (`.gitleaksignore` ou `--baseline-path`) para os 18 achados antigos, depois de confirmar que nenhum é segredo válido | `.github/workflows/supply-chain.yml` | Baixo a médio |
| T4 | Resolver os 22 testes Rust que ainda falham, conforme a decisão D2 da seção 4 | `src-tauri/src/proxy/` | Baixo depois da decisão |
| T5 | Corrigir o estouro em `commands/patch.rs` (arquivo com menos de 25 bytes faz `n - 25` estourar) ou remover o comando, conforme a decisão D3 | `src-tauri/src/commands/patch.rs` | Baixo |

### Prioridade média (melhorias técnicas e visuais)

| # | Tarefa | Onde | Esforço |
| -- | -- | -- | -- |
| T6 | Trocar `window.alert`/`window.confirm` (9 chamadas) pelo `ModalDialog` e pelos toasts do app | Segurança, Pool de proxies, Raciocínio, Reescrita de prompt | Baixo |
| T7 | Tempo limite (`AbortController`) e erros tipados (`Error` com status HTTP) em `request()`, para a interface não travar em "Carregando..." | `src/utils/request.ts` e chamadas longas (importação, aquecimento) | Baixo |
| T8 | Dividir `ApiProxy.tsx` (3.957 linhas) e `Settings.tsx` (2.667) em um componente por aba, como em `components/settings` | `src/pages/` | Médio |
| T9 | Extrair `applyThemeAndLanguage()` para substituir os 4 blocos repetidos | `src/App.tsx` | Baixo |
| T10 | Acessibilidade: `type="button"` nos 572 botões, suporte a teclado nas 12 `div` clicáveis e regra `eslint-plugin-jsx-a11y` | `src/` | Médio, mecânico |
| T11 | Reduzir os 140 usos de `any`, começando pelos tipos de `request()` e das respostas da API | `src/` | Médio, gradual |
| T12 | Remover `console.log` de produção (35 chamadas) ou passar por um logger que só imprime em modo debug | `src/` | Baixo |
| T13 | Ajustes visuais (seguindo [docs/DESIGN.md](DESIGN.md), que também lista as telas que ainda faltam passar para o tema escuro): abas de Proxy da API quebram em 2 linhas em português; "Ver Todas as Contas" e "Taxa de Ativos" quebram em 1280px no Painel | `src/pages/ApiProxy.tsx`, `src/pages/Dashboard.tsx` | Baixo |
| T14 | Reduzir `unwrap()` nos caminhos de requisição com o lint `clippy::unwrap_used` só em `proxy/`, para que um payload malformado não derrube a task | `src-tauri/src/proxy/` | Médio, incremental |

### Prioridade baixa

| # | Tarefa | Onde | Esforço |
| -- | -- | -- | -- |
| T15 | Completar traduções: es, ja, ko, ar, my, tr e vi sem ~500 de 2.677 textos; ru sem 423; zh-TW sem 278. `npm run check:i18n` mostra o que falta | `src/locales/` | Médio por idioma |
| T16 | Reescrever o `README.md` para o fork: o atual é o do upstream, com links de release e patrocinadores do projeto original | `README.md` | Baixo |
| T17 | Rotina semanal de sincronização com o upstream num branch `upstream-sync`, mantendo as mudanças do fork em commits isolados | Processo | Baixo |
| T18 | Verificar se a pasta `workflows/` na raiz duplica `.github/workflows/` e removê-la se for cópia | `workflows/` | Baixo |
| T19 | Adaptador de upstream oficial (trait `UpstreamProvider` com Gemini API/Vertex e Anthropic API por chave), só depois da decisão D1 | `src-tauri/src/proxy/upstream/`, `token_manager.rs` | Alto |

Fora de escopo, de propósito: a área de teste de User-Agent (simulação de impressão digital do cliente) e qualquer ampliação de troca automática entre contas ou assinaturas.

## 4. Decisões em aberto

Estas decisões são do dono do repositório. Comente na issue ou PR correspondente antes de implementar.

- **D1. Objetivo e implantação do fork.** Uso pessoal, contribuição de volta ao upstream ou base de um produto próprio? Roda só localmente ou num servidor acessado por outras pessoas? E o upstream deve passar a usar chaves oficiais de API (Gemini API/Vertex, Anthropic API) em vez de contas de consumidor? Essa última opção remove o risco de termos de uso e destrava a T19.
- **D2. Os 22 testes Rust que ainda falham no `main`.** 17 cobrem partes que imitam o cliente oficial ou contornam limites (12 de reescrita de identidade do prompt, 3 de detecção de User-Agent desatualizado, 1 de alinhamento do orçamento de raciocínio ao cliente oficial, 1 de "resgate otimista" de contas limitadas). Como essas partes não serão mantidas, a sugestão é marcar esses testes como ignorados com o motivo, ou remover o código e os testes juntos. Os outros 4 cobrem assinaturas de raciocínio em turnos só de texto: o código mudou de propósito para não guardar esses turnos e os testes ficaram antigos. Falta decidir qual comportamento vale (atualizar os testes ou voltar o comportamento antigo).
- **D3. `commands/patch.rs`.** O comando altera o binário do app desktop de um terceiro para desligar uma verificação. A sugestão é remover o comando; se ficar, corrigir o estouro da T5.

## 5. Como contribuir

1. Leia o [`AGENTS.md`](../AGENTS.md): correções de comportamento entram primeiro no pipeline (`src-tauri/src/proxy/pipeline/`) e não nos adaptadores; nenhum lock síncrono atravessa `.await`; mudanças em auth, config ou credenciais precisam de teste no ponto de entrada real.
2. Escolha um item da seção 3, crie um branch a partir do `main` e mantenha uma PR por problema, com commits que possam ser revertidos um a um.
3. Preencha o template de PR (`.github/PULL_REQUEST_TEMPLATE.md`), incluindo o plano de reversão.
4. Rode antes de abrir a PR:
   - `cd src-tauri && cargo fmt -- --check`
   - `cd src-tauri && cargo clippy --all-targets --all-features`
   - `npx tsc --noEmit` e `npm run build`
   - a lista de testes críticos do CI (`.github/workflows/ci.yml`) com `--test-threads=1`
   - `npm test` e `npm run check:i18n`
5. Todo campo novo de configuração precisa existir também como variável de ambiente (paridade com o modo headless). Textos novos da interface entram no mínimo em `en.json` e `pt.json`.
6. Nunca inclua segredos, tokens ou dados pessoais em código, logs, testes ou fixtures. O repositório é público.

### Rodar localmente

- Frontend: `npm ci` e `npm run dev` (Vite na porta 1420, que repassa `/api` para 8045).
- Headless: defina `ABV_MASTER_KEY` (64 caracteres hexadecimais, por exemplo `openssl rand -hex 32`) e `ABV_WEB_PASSWORD` (12 caracteres ou mais) antes de subir o backend. Detalhes em [docs/security-credentials.md](security-credentials.md) e [docs/gateway-security-config.md](gateway-security-config.md).
- O `package-lock.json` usa `registry.npmjs.org`. Se uma dependência nova trouxer `registry.npmmirror.com` de volta, troque o host antes de abrir a PR.
