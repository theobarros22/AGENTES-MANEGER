# AgentsRoom 1.324.0 e a evolução do AGENTES-MANEGER

Estudo técnico de 11 de dezembro de 2026. O objetivo é transformar o acompanhamento de CLIs em um fluxo de trabalho por projeto, com entrega reproduzível e revisão vinculada ao commit. O AgentsRoom serve de referência para coordenação, continuidade e decisões humanas.

## 1. Estado do AGENTES-MANEGER

| Estado no levantamento | Evidência | Consequência para o plano |
|---|---|---|
| **Branch principal, `283c561`, v5.0.6** | O app usa Tauri v2, React e Rust. O roteamento atual inclui painel, contas e monitor. Os manifestos e entradas estão em [package.json](../package.json), [App.tsx](../src/App.tsx) e [Cargo.toml](../src-tauri/Cargo.toml). | Reutilizar a interface React e a ponte Tauri. A coordenação de tarefas aparece como uma área da aplicação, separada do caminho de requisições do gateway. |
| **Agentes nativos em revisão** | A PR #5, com referência `6e84366` no levantamento, acrescenta a área `NativeAgents.tsx`, a ponte Rust `native_agents.rs` e o supervisor em `native_agents/manager.py`. A proposta registra uma conta ativa por serviço e o estado `quota` para uma execução que encontra o limite do provedor. | Confirmar a integração da PR antes de usar suas rotas como base estável. Provar o contrato de tarefa e revisão com um executor de teste enquanto a revisão avança. |
| **Orquestração proposta neste documento** | A próxima entrega envolve projetos, tarefas, worktrees, entregas verificadas e decisões de revisão. | O objetivo do piloto é provar o ciclo de uma tarefa real, incluindo erro, correção, retomada e identificação do commit aprovado. |

A opção tomada neste plano é estender a camada de execução nativa do próprio AGENTES-MANEGER quando ela estiver integrada. O primeiro fluxo é **implementação → verificação → revisão → integração**. [PR de agentes nativos](https://github.com/theobarros22/AGENTES-MANEGER/pull/5)

## 2. Escopo e evidência da análise

O REA identificou o instalador como PE x86 e o 7-Zip confirmou o empacotador NSIS. Dentro dele, `app-64.7z` contém um executável AMD64 e `resources/app.asar`. O manifesto desse ASAR declara versão `1.324.0` e entrada `dist-electron/main.js`. O executável e o ASAR da instalação avaliada coincidiram com os extraídos pelo SHA-256. O ZIP do site tem 397 entradas de arquivo e recursos de Next.js. Os fluxos de produto foram cotejados com as páginas públicas do fabricante.

| Artefato | SHA-256 |
|---|---|
| Instalador `AgentsRoom-1.324.0-x64.exe` | `e870f08d048be3189e0ba10547a428cde6e339f432886e652e89f4138e9cfdc6` |
| Executável AMD64 interno | `f2ee4acfcd1750842750198d4579d22b1d76763db0a038bd4be39e5cde79c617` |
| `resources/app.asar` | `28a9dcc0ebfbedce5aefa6e6515a378eee39025f2d0160e043f81e0d8ceeb82a` |
| `agentsroom.dev.zip` | `bd1d522dc81124cd32d5e51689a31c7751f740f8caa04f186426f225182e8787` |

O REA concluiu a análise estrutural de sete módulos extraídos, com zero erros de parse. O grafo desse recorte tem 121 nós e 137 relações. As referências a caminhos e linhas nas seções 3 a 6 dizem respeito a arquivos internos do AgentsRoom. Resultados de latência, retomada de processos e comportamento de serviços requerem o ensaio de execução da seção 10.

## 3. Arquitetura técnica observada

~~~mermaid
flowchart LR
    Pessoa["Operador"] --> UI["Renderer React<br/>projetos, tarefas, terminais, revisão"]
    UI --> Preload["Preload Electron<br/>API IPC"]
    Preload --> Host["Processo principal<br/>sessões, Git e execução de equipes"]
    Host --> PTY["node-pty e ConPTY no Windows"]
    PTY --> CLI["CLIs de agentes"]
    CLI --> MCP["Ferramentas MCP de projeto e equipe"]
    MCP --> Estado["Estado durável da execução<br/>notas, sinais e timeline"]
    Estado --> Host
    Host --> UI
~~~

| Camada | Tecnologia e responsabilidade | Evidência |
|---|---|---|
| Aplicativo desktop | Electron separa processo principal, preload e interface. O bundle principal trabalha com janelas, processos, Git, ferramentas e estado. | Entradas `dist-electron/main.js` e `dist-electron/preload.js` no ASAR. O preload publica `electronAPI`, com operações explícitas para terminal, worktree e equipe. |
| Interface | React empacotado. O terminal usa xterm.js para apresentar o fluxo de caracteres e os controles de um terminal interativo. O fabricante identifica React Flow no editor de equipes. | `dist/assets/index-BfRA0qHz.js`, `dist/assets/Terminal-DqwF71UR.js` e [Agent Teams](https://agentsroom.dev/features/teams). |
| Processos | Adapta o lançamento ao provedor, ao ambiente e à pasta de trabalho. No caminho Windows observado, `node-pty` abre o terminal, com tentativa de ConPTY empacotado e alternativa do sistema. | `dist-electron/main.js` perto das linhas 6256 e 6262. A versão empacotada de `node-pty` é `1.2.0-beta.18`. |
| Integração com os agentes | Oferta de ferramentas por MCP. O servidor de equipe usa JSON-RPC 2.0 sobre stdin/stdout e implementa descoberta e chamada das ferramentas. | `electron/team-mcp-server.cjs`, linhas 1465 e 1511–1534. Há servidores MCP separados para funções de aplicativo, equipe e testes. |
| Coordenação | Um runner interpreta uma definição de equipe, lança etapas, registra evidência e processa transições. A UI usa a API do host para ver e controlar a execução. | `dist-electron/main.js`, regiões 4329–4351, e módulos `teamRunLifecycleContract.cjs`, `teamRouteCheck.cjs` e `teamPendingCompletion.cjs`. |
| Dados do run | Store local por execução com estado em JSON, timeline em JSONL, notas em Markdown e sinais de entrega. A implementação local grava arquivos de estado em temporário antes de renomear. | `teamRunStore.cjs`, linhas 43–77, `team-mcp-server.cjs`, linhas 166–172, e caminho de dados no bundle principal. |
| Transcrições | O app tem leitura específica de logs de provedores para apresentar conversa e recuperar contexto. O bundle reconhece rollouts JSONL do Codex. Há uso de `node:sqlite` em rotas específicas, inclusive leitura de estado de sessões Codex. | `dist-electron/main.js`, regiões 5198–5200 e 6198–6201. O estado da equipe foi identificado pelos arquivos do run acima. |
| Serviços opcionais | A documentação descreve mobile, sincronização de biblioteca, WSL, SSH e execução na nuvem como caminhos distintos. A captura tem estrutura de site Next.js. A origem e o destino dos dados variam por recurso. | [Descrição do produto](https://agentsroom.dev/) · [WSL](https://agentsroom.dev/features/wsl-ai-agents). |

## 4. Como projeto, tarefa, agente e sessão se encaixam

| Conceito | O que representa | Efeito sobre a coordenação |
|---|---|---|
| **Projeto** | A pasta ou conjunto de pastas de trabalho, o quadro e os agentes associados. Pode usar um ambiente local ou remoto conforme configuração. | Define a raiz de execução e o contexto inicial. Vários projetos podem rodar lado a lado. |
| **Agente salvo** | Identidade do integrante do projeto, com papel, CLI, modelo e configuração. A caixa de entrada acompanha essa identidade. | Permite que uma mensagem chegue ao mesmo integrante depois de fechar o console ou trocar o provedor. |
| **Sessão** | Uma conversa concreta de CLI com diretório de trabalho, identificação nativa quando disponível e processo associado enquanto aberto. | Serve para retomar a conversa, mostrar terminal e transcrição, e medir atividade. |
| **Ticket** | Uma unidade de trabalho no backlog, com corpo, etapa do quadro e definição do executor. O contrato prevê agente ou equipe como alternativas para a mesma tarefa. | A entrada em uma coluna pode abrir uma execução, manter ou selecionar sessão e aplicar instruções da coluna. |
| **Definição de equipe** | Grafo reutilizável com papéis, provider/modelo por etapa, regras de passagem, verificações e pausas. | A mesma equipe pode executar tarefas diferentes sem reconstruir a sequência em cada prompt. |
| **Execução da equipe** | Instância do grafo com um ticket ou um briefing, estado corrente, ciclos, sessões, notas e base de Git. | Preserva o que aconteceu em uma tarefa mesmo quando o fluxo é reaberto ou os consoles são encerrados. |
| **Worktree** | Checkout Git separado que pode ser preparado para uma tarefa ou agente. | Delimita o conjunto de arquivos alterados e facilita comparar o diff com a base. As permissões de processo pertencem ao ambiente de execução. |

A ação de iniciar uma tarefa passa pelo coordenador do quadro. O binário inclui lógica para bloquear o início por agentes em um ticket marcado, conferir quem foi definido como executor e informar quando uma configuração de coluna troca a seleção original do ticket. É uma distinção útil entre **o pedido do usuário** e **as regras aplicadas na entrada da coluna**. `backlogAgentLockMcp.cjs`, `backlogLaneEnteredMcp.cjs` e [catálogo do produto](https://agentsroom.dev/features).

## 5. Como o Teams encaminha o trabalho

### Entrada e criação da execução

1. Um ticket é atribuído a uma equipe ou um briefing é enviado diretamente à equipe. O início pelo agente pode gerar um cartão de autorização. O contrato publicado no pacote distingue a aprovação, a espera e a ausência de início.
2. O runner abre uma execução com identidade própria, estado e referência de Git. Quando o ticket exige worktree, o diretório de trabalho da execução é preparado. Versões recentes registram o estado do run sob o projeto, de forma que limpar o worktree não elimine o histórico da execução.
3. A primeira etapa recebe o briefing e as instruções do papel. A etapa seguinte pode receber o relato anterior, acessar o diff, ler o caderno compartilhado e consultar a sua caixa de entrada.
4. No modo **Relay**, uma sessão percorre as etapas e assume os papéis sucessivos no mesmo contexto. No modo **Team**, cada papel tem sua própria sessão e pode trocar mensagens conforme as conexões do grafo ou em comunicação livre, de acordo com a configuração. A passagem automática ou manual é uma opção da etapa. [Descrição oficial de Teams](https://agentsroom.dev/features/teams)

### A entrega entre etapas

O método `team_complete_step` recebe um resumo, riscos, sugestões de teste e indicadores usados no roteamento. O handler valida a forma e os limites do relato, resolve a etapa ativa, verifica atualidade e grava um sinal com `runId`, `nodeId`, `agentId`, ciclo e horário. Ramos paralelos têm arquivos de sinal distintos. O módulo de proteção contra duplicatas recusa uma segunda entrega recente da mesma execução, etapa e ciclo enquanto a primeira está pendente. A resposta da ferramenta confirma a gravação do sinal. O processamento da passagem ocorre depois pelo runner. `team-mcp-server.cjs`, linhas 406 e 1376–1453, e `teamPendingCompletion.cjs`, linhas 33–51.

O diff ocupa um canal de evidência próprio. A ferramenta `team_read_diff` procura a base registrada, pode usar a base específica do ramo e inclui arquivos novos sob limites de tamanho. Assim o revisor tem como examinar alterações concretas além do resumo do implementador. `team-mcp-server.cjs`, linhas 642–645 e 1233–1296, e `teamReadDiff.cjs`.

### Decisão de rota, verificação e recuperação

| Mecanismo | Comportamento observado ou documentado |
|---|---|
| **Condições** | A validação local recebe as rotas aplicáveis da etapa. Há verificações por flags e combinação AND/OR. Quando faltam as flags exigidas e inexiste alternativa, a entrega pode ser recusada. Um resultado que não encaixa nas condições pode gerar aviso. O fabricante descreve desempate por maior especificidade da rota. |
| **Verificação por comando** | O runner admite verificação de entrada e um comando de verificação de saída por nó. O resultado do comando tem código de saída, duração e indicação de timeout. Quando configurado como verificação do runner, o resultado alimenta a decisão do grafo. |
| **Pausa deliberada** | Um nó de espera pode pedir uma decisão humana. A execução preserva o contexto e segue a rota correspondente à resposta. O painel diferencia uma etapa aguardando resposta de um atraso operacional. |
| **Ramos paralelos** | Ramos podem escrever a entrega independentemente. O código de junção registra relatos e combina indicadores booleanos com AND quando ambos existem. A configuração da equipe define o que precisa passar para avançar. |
| **Ciclos e novas tentativas** | O limite de ciclos coloca o run em bloqueio quando a equipe insiste em voltar para uma etapa. A validação de configuração também distingue novas tentativas por falha de verificação, retrabalho, crash ou timeout. |
| **Prova de progresso** | Um nó pode observar uma nota, um arquivo de verificação ou um artefato. O contrato prevê avisos quando a evidência deixa de avançar e quando volta a mudar. A configuração trabalha com minutos e a sinalização depende da fonte escolhida. |
| **Encerramento** | Depois do último nó, pode haver uma espera explícita por finalização. A execução pode ser devolvida a uma etapa no mesmo run. O registro de fechamento distingue o ator e o motivo. Existe finalização por inatividade em algumas configurações, com possibilidade de manter o ticket em revisão. |

Os pontos principais estão em `teamRouteCheck.cjs`, `teamEdgeLint.cjs`, `teamsProgressCheck.cjs`, `teamsRetryPolicy.cjs`, `teamRunLifecycleContract.cjs` e `dist-electron/main.js` perto de 3957 e 4349. [Regras e modos documentados pelo fabricante](https://agentsroom.dev/features/teams)

Os estados do run incluem `pending`, `running`, `awaiting-handoff`, `awaiting-user`, `awaiting-finalization`, `blocked`, `done` e `cancelled`. O detalhe mais útil para o nosso painel está em `awaiting-handoff`. No contrato do AgentsRoom, ele pode significar tanto uma passagem manual pendente quanto um comando de verificação em execução. Vale mostrar a **causa visível da espera**, como “executando testes” ou “aguardando revisão”.

## 6. Comunicação, saúde da sessão e continuidade

**Há uma caixa permanente e uma conversa de execução.** O AgentsRoom expõe ferramentas de caixa de entrada dos agentes salvos e ferramentas restritas ao run da equipe. Na caixa permanente, o remetente consulta os integrantes, envia e recebe um ID. O fabricante descreve persistência antes da entrega para suportar console ocupado ou fechado. O contrato do pacote prevê consultar a situação por destinatário e distinguir enviado à fila, entregue, lido, aceito, recusado e respondido. No Teams, `NOTES.md` guarda as decisões comuns e a timeline conserva as transições do run. `agentMailMcpHandlers.cjs`, `agentMailMcpTools.cjs` e `team-mcp-server.cjs`. [Agent Messaging](https://agentsroom.dev/features/agent-messaging)

**O estado do console vem de mais de uma fonte.** O produto apresenta estados como trabalhando, solicitando entrada, concluído e disponível. O bundle registra eventos de hooks como envio de prompt, solicitação de permissão e fim de sessão. A documentação também descreve sinais derivados da saída do terminal. Os caminhos variam por provedor. A mensagem exibida pelo agente e o resultado medido de um teste têm origens distintas. Para o nosso motor, o segundo sustenta a aprovação, enquanto a primeira ajuda a explicar o progresso. [Status do agente](https://agentsroom.dev/features/agent-status-tracking) · [Hooks do Claude no ecossistema AgentsRoom](https://agentsroom.dev/blog/claude-code-hook-events-lifecycle)

**Retomar, bifurcar e entregar contexto têm resultados distintos.** A retomada usa a sessão nativa quando existe e o adapter a reconhece. O módulo de recibos prevê novo início quando não há conversa recuperável e um resultado de espera quando faltam recursos para abrir um console. A documentação descreve fork nativo para alguns CLIs e uma nova sessão com histórico entregue aos demais. Também descreve um handover salvo no projeto seguido de reinício em conversa limpa. O nosso painel deve indicar o que ocorreu, pois um novo processo pode recuperar o contexto de trabalho sem recuperar a sessão original. `agentResumeReceipt.cjs` e `agentRestartMcpTool.cjs`. [Fork e handover no catálogo](https://agentsroom.dev/features)

**Uma execução pode esperar recurso antes de abrir a sessão.** O bundle separa limite de processos abertos, limite de agentes ativos e limiar de memória livre. O recibo informa que o lançamento foi guardado e por que está esperando. A instrução operacional útil para nós é permitir que o mesmo pedido continue visível na fila, com seu motivo e seu ID, até que o worker decida iniciá-lo. `dist-electron/main.js` perto de 4358 e `agentResumeReceipt.cjs`, linhas 33–61.

**A revisão usa artefatos.** O produto agrupa alterações por agente e disponibiliza a revisão de planos. A integração com worktrees ajuda a atribuir mudanças a uma tarefa. O fabricante documenta preparação de dependências, além do transporte de configuração de ambiente quando habilitado. Para o nosso ambiente, cada projeto deve definir quais recursos e perfis de execução são autorizados. [Worktrees](https://agentsroom.dev/features/git-worktrees) · [Revisão de plano](https://agentsroom.dev/features/plan-review)

## 7. O que implementar no AGENTES-MANEGER

| Prioridade | Capacidade | Encaixe no projeto |
|---|---|---|
| **P0** | Projetos e fila | Começar na área de agentes nativos prevista na PR #5. O painel mostra projeto, tarefa, etapa, executor, motivo de espera e a próxima decisão. |
| **P0** | Checkout por tarefa de escrita | Registrar a raiz canônica, a worktree, o branch e o SHA base antes de iniciar o CLI. O serviço de agentes recebe o diretório resolvido e a identidade do perfil selecionado. |
| **P0** | Entrega com provas | O implementador registra o resumo e os artefatos. O supervisor executa a verificação em um checkout exclusivo do SHA entregue e registra esse SHA junto ao código de saída, timeout, duração e referência ao log. |
| **P0** | Revisão vinculada ao SHA | O cartão de revisão mostra o diff, o commit entregue e o resultado dos testes. A integração exige decisão explícita de um ator autorizado para o SHA que será integrado. |
| **P1** | Caixa de decisões e mensagens | Persistir a mensagem ou a decisão antes de avisar o destinatário. Vincular ao projeto, à tarefa e à execução. Mostrar fila, entrega e leitura como fatos distintos. |
| **P1** | Continuidade | Reconciliar a sessão pelo identificador nativo quando disponível. Registrar retomada, nova tentativa ou handover para outra sessão com a origem do contexto. |
| **P2** | Equipes configuráveis | Acrescentar grafo, ramos e junção quando o fluxo inicial e um segundo caso recorrente provarem essa necessidade. |

O piloto mantém a supervisão no backend e a interface React como projeção do estado. A ponte Tauri expõe operações tipadas para iniciar, consultar e solicitar decisões. A modalidade headless usa o mesmo contrato de execução quando for implementada. O registro da tarefa, sua caixa e seus arquivos de revisão ficam no domínio de agentes. O gateway continua responsável pelo tráfego e pelas configurações dos serviços.

~~~mermaid
flowchart LR
    U["Operador ou integrador"] --> UI["Tela de agentes em React"]
    UI --> T["Comandos e eventos Tauri"]
    T --> S["Supervisor de agentes"]
    S --> G["Git e worktree da tarefa"]
    S --> C["CLI no perfil selecionado"]
    S --> E["Estado, entregas e decisões"]
    S --> Q["Verificação autorizada do projeto"]
    Q --> E
    E --> T
~~~

### Cenários iniciais

| Projeto | Tarefa | Prova exigida na entrega |
|---|---|---|
| Editor multicâmera | Verificar a sincronização do vídeo exportado. | SHA revisado, comando e tabela de erro por câmera e evento. |
| Editor audiovisual | Comparar o resultado de uma mudança visual. | SHA, regressão pertinente e demonstração local com referências às versões. |
| Seleção de fotos | Verificar um ajuste na seleção ou no tratamento. | Conjunto de casos, métricas e pendências informadas ao revisor. |
| Plataforma de clipes | Conferir o fluxo de submissão e fechamento de campanha. | Casos de link e autoria, registro de aceite e critério de encerramento. |

## 8. Contratos de execução

| Registro | Campos mínimos |
|---|---|
| **Projeto** | ID, ambiente, raiz Git canônica, base, pasta de evidências e política de integração. |
| **Executor** | ID estável, papel, serviço, perfil autorizado, modelo e capacidades verificadas, como iniciar e retomar. |
| **Execução** | ID, ticket, projeto, tentativa, etapa, sessão, worktree, SHA base, SHA entregue, estado e motivo da última transição. |
| **Entrega** | Versão do esquema, run, etapa, tentativa, resumo, arquivos, SHA, verificações, artefatos e pendências. |
| **Decisão** | ID, revisão, SHA aprovado ou recusado, ator, escolha e horário. |
| **Evento e mensagem** | Identidade estável, referência ao run, origem, sequência, estado e chave de idempotência. |

**Identidade e cota.** A execução conserva serviço e perfil escolhidos no lançamento. O evento de limite gera o estado `quota`, preserva a referência de sessão e apresenta o motivo ao operador. A retomada usa o perfil original, após o serviço voltar a aceitar o trabalho. Conta ativa, tarefa, tentativa e sessão são entidades distintas.

**Reinício.** Persistir a intenção de lançamento antes de criar o processo. Ao voltar, reconciliar o vínculo do processo ou da sessão antes de decidir a próxima transição. Uma associação incerta aparece para inspeção. Um evento duplicado com a mesma chave e tentativa retorna o resultado registrado.

**Isolamento.** A worktree delimita arquivos do ticket. A política de capacidades do executor define o acesso a arquivos, comandos e destinos. Revisores recebem o diff e as ferramentas de verificação pertinentes. Contas e credenciais ficam referenciadas pelo identificador do perfil.

**Revisão.** Mensagens de terminal e do agente podem explicar o progresso. Antes do teste, o supervisor cria um checkout exclusivo e limpo do SHA entregue. Durante a verificação, as fontes versionadas permanecem fixas e as saídas são gravadas no diretório de evidências. O supervisor confirma o SHA e a integridade das fontes antes de aceitar o resultado. A aprovação vincula a decisão a esse resultado, à referência do artefato e ao SHA testado. Uma alteração posterior gera nova revisão e nova verificação. Limites de ciclos encerram a repetição em um estado acionável, com histórico para inspeção.

~~~mermaid
stateDiagram-v2
    state "Em execução" as Execucao
    state "Aguardando decisão" as Decisao
    state "Pausada por cota" as Cota
    state "Verificando" as Verificando
    state "Em revisão" as Revisao
    state "Em correção" as Correcao
    state "Pronta para integrar" as Pronta
    state "Vínculo a reconciliar" as Incerta
    [*] --> Fila
    Fila --> Execucao: supervisor assume
    Execucao --> Decisao: decisão necessária
    Decisao --> Execucao: resposta aplicável registrada
    Execucao --> Cota: serviço atingiu o limite
    Cota --> Execucao: mesmo perfil disponível
    Execucao --> Verificando: entrega registrada
    Verificando --> Revisao: prova disponível
    Verificando --> Correcao: teste falhou
    Revisao --> Correcao: revisão pediu ajuste
    Correcao --> Execucao: nova tentativa identificada
    Revisao --> Pronta: revisão aprova o SHA
    Pronta --> Integrada: integrador confirma
    Execucao --> Incerta: vínculo do processo incerto
    Incerta --> Execucao: sessão reconciliada
    Incerta --> Fila: nova tentativa autorizada
~~~

### Exemplo de entrega

Identificações e valores ilustrativos do contrato proposto.

~~~json
{
  "schemaVersion": 1,
  "projectId": "editor-multicamera",
  "ticketId": "SYNC-EXEMPLO",
  "runId": "execucao-exemplo",
  "stepId": "implementacao",
  "attempt": 2,
  "baseSha": "<sha-base>",
  "headSha": "<sha-entregue>",
  "summary": "Mede o erro de sincronismo do vídeo exportado.",
  "changedFiles": ["scripts/verificar_exportacao.py"],
  "checks": [
    {
      "name": "sincronia-exportada",
      "testedSha": "<sha-entregue>",
      "status": "passed",
      "resultRef": "artefatos/resultado-sincronia.json"
    }
  ],
  "pending": ["Repetir o ensaio com material de gravação autorizado."]
}
~~~

## 9. Ordem de implementação e critérios de aceite

Os itens 1 a 4 estão implementados no piloto descrito em [ORCHESTRATION_PILOT.md](ORCHESTRATION_PILOT.md), com executor de teste. Os itens 5 a 7 dependem em parte da PR #5.

1. **Projetar a fila e a revisão a partir dos estados do supervisor.** Começar com um projeto e um executor de teste. O operador deve identificar o ticket, a tentativa em execução, o motivo da espera e a ação disponível sem ler o terminal inteiro.
2. **Amarrar execução e Git.** Preparar a worktree, verificar o SHA de base antes do lançamento e publicar o diff no cartão. Duas tarefas simultâneas do mesmo repositório devem gerar worktrees e diffs atribuíveis.
3. **Comprovar o caminho de erro.** Executar um teste controlado que falha, registrar seu código de saída e abrir uma correção. Quando o implementador envia um relato positivo mas o comando falha, a verificação continua marcada como falha.
4. **Amarrar teste e autorização à versão.** Iniciar o teste para um SHA enquanto a worktree do implementador contém alterações locais, e verificar que o supervisor usa a árvore limpa daquele SHA. Após a aprovação, mudar o commit e exigir um novo teste e uma nova decisão. Conferir que repetir a mesma confirmação gera uma única transição.
5. **Reconciliar após reinício.** Derrubar o processo de teste entre o lançamento e o recibo. Ao voltar, identificar a sessão ou exibir o vínculo incerto. Uma mensagem pendente de revisão deve conservar o mesmo ID.
6. **Validar o limite de serviço.** Simular um evento de quota. Confirmar o estado, o motivo e o vínculo com o perfil original. A verificação local deve usar um executor de teste, sem consumir a franquia de uma conta real.
7. **Medir o piloto.** Registrar o tempo para encontrar a próxima ação, o tempo até a revisão, a quantidade de passagens manuais e os reinícios recuperados. Usar esses dados para priorizar a caixa persistente e a configuração de equipes.

## 10. Ensaio de bancada e reprodução da investigação

Use um repositório Git de teste, uma mudança pequena com teste reproduzível e dois CLIs autorizados. Rode os mesmos casos no AgentsRoom e no piloto quando houver implementação.

| Caso | O que registrar |
|---|---|
| Ticket em worktree | Diretório efetivo, branch, SHA de base e diferença em relação à árvore principal. |
| Passagem para revisão | O resumo, os riscos, os arquivos e a origem da prova que chegou ao revisor. |
| Teste falha | Código de saída, decisão tomada pelo runner e histórico da tentativa de correção. |
| Operador precisa responder | Autoridade da escolha, resposta registrada e etapa retomada. |
| Destinatário fechado | ID da mensagem antes da entrega e recibo após abrir e ler. |
| Reinício no meio da execução | Sessão preservada ou recuperada, última transição e quantidade de lançamentos duplicados. |
| Revisão do commit | SHA exibido, decisão guardada e comportamento após mudar o HEAD. |

Para repetir a análise estática, liste o NSIS com 7-Zip, extraia `app-64.7z` e então `resources/app.asar`. Confira os hashes da seção 2. Selecione `team-mcp-server.cjs`, `teamRunLifecycleContract.cjs`, `teamRunStore.cjs`, `teamRouteCheck.cjs`, `teamPendingCompletion.cjs`, `agentMailMcpHandlers.cjs` e `backlogLaneEnteredMcp.cjs` em `electron/`. O comando `analyze-javascript-application` do REA, em modo estrutural e com seleção explícita dos módulos, reproduz o recorte. O bundle principal e o preload complementam a leitura da ponte Electron. [Recursos públicos do AgentsRoom](https://agentsroom.dev/features)
