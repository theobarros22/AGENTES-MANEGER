# Contas nativas Claude Code e Codex

Extensão pessoal de [theobarros22/AGENTES-MANEGER](https://github.com/theobarros22/AGENTES-MANEGER), integrada à **própria interface Antigravity Tools** na seção **Agentes**. Usa os CLIs oficiais e as assinaturas do titular, sem proxy Antigravity nem substituição do modelo solicitado.

## Uso

1. Abra a versão personalizada do Antigravity Tools e selecione **Agentes** no menu.
2. Escolha **Claude Code** ou **Codex / ChatGPT**. Cadastre um nome para cada conta.
3. Clique em **Entrar**, conclua o login no navegador oficial e use **Verificar login**.
4. Só uma conta por serviço fica ativa. Para usar outra, clique em **Usar esta conta** nela.
5. Informe o modelo disponível na sua assinatura, a pasta de trabalho e a tarefa. Clique em **Executar**.

É necessário Python 3.11+ e os CLIs oficiais instalados. O executável incorpora o código do supervisor; não é necessário instalar pacotes pip. A interface existente e as contas Antigravity continuam disponíveis.

## Comportamento e limites

- Cada serviço tem uma única conta ativa. A tarefa roda nessa conta e com o modelo informado.
- Quando o cliente oficial informa que o limite de uso da assinatura acabou, a tarefa para com o estado **Limite de uso da assinatura atingido**. Ela não passa para outra conta: contornar limites de uso com várias contas contraria os termos da Anthropic e da OpenAI e pode levar ao bloqueio das contas. Aguarde a renovação.
- Um `429` genérico, falha de rede ou de login aparece como falha comum.
- Trocar a conta ativa é uma ação manual sua, válida para as próximas tarefas.
- A seção não injeta logins em Claude Desktop, ChatGPT, extensões ou janelas externas abertas do Codex.
- As permissões nativas continuam valendo. Uma tarefa que precisa de aprovação humana pode parar; o módulo não usa bypass de sandbox/permissões.
- Uma tarefa supervisionada por vez; limite de uma hora; cancelamento encerra apenas a árvore de processos pertencente à tarefa. Fechar a interface não cancela a tarefa.

## Dados locais

Por padrão: `%LOCALAPPDATA%\AGENTES-MANEGER\data` no Windows. Os perfis usam diretórios privados distintos em `profiles/`, com `CLAUDE_CONFIG_DIR` ou `CODEX_HOME` próprio. Login e renovação de tokens pertencem aos CLIs oficiais. O banco SQLite contém nomes, tarefas, estados e saídas locais. Não envie esse diretório ao GitHub.

A ponte Rust incorpora `manager.py` no executável e o extrai para um arquivo de código com nome derivado de hash. A comunicação usa JSON via stdin/stdout, com ações permitidas explicitamente e resposta limitada por timeout. A interface web usa a mesma ponte na rota administrativa autenticada `POST /api/native-agents`. Em servidor sem interface gráfica, faça o login pela CLI do módulo no próprio servidor.

## CLI e testes

```powershell
python native_agents/manager.py profiles
python native_agents/manager.py add claude "Pessoal 1"
python native_agents/manager.py login ID_DO_PERFIL
python native_agents/manager.py auth-status ID_DO_PERFIL
python native_agents/manager.py run claude --model sonnet --cwd C:\projeto --prompt "Revise este projeto"
python native_agents/manager.py enable ID_DO_PERFIL
python -m unittest discover -s native_agents -p test_manager.py -v
```

`--data` ou `AGENTES_MANAGER_HOME` altera o diretório na CLI. `AGENTES_PYTHON` seleciona o interpretador no backend Rust. Testes cobrem processos reais simulados, isolamento, conta ativa única, parada por limite de uso sem troca, falhas de rede, timeout, stdin bloqueado, cancelamento, lock entre workers e a ponte JSON. O teste Rust `modules::native_agents::tests` exercita a persistência pela ponte real sem credenciais.

Testes offline não comprovam compatibilidade de todas as versões dos CLIs. A validação real exige login manual do titular. O módulo não tenta burlar limites ou permissões dos provedores.

Base original: [lbjlaq/Antigravity-Manager](https://github.com/lbjlaq/Antigravity-Manager). Licença e créditos preservados: CC BY-NC-SA 4.0. Uso pessoal.

## Visão geral das contas (página Contas e Painel)

A ação `overview` do bridge devolve, para cada perfil, o e-mail, o plano, se há login, a cota que sobra nas janelas de 5 horas e semanal (com a hora em que renova) e o último uso. Ela é só leitura:

- **Claude Code:** lê `.credentials.json` e `.claude.json` do `CLAUDE_CONFIG_DIR` do perfil e consulta `GET https://api.anthropic.com/api/oauth/usage` com o token desse login. Se o token estiver vencido, não chama a rede e pede para renovar o login.
- **Codex:** lê `auth.json` do `CODEX_HOME` do perfil e consulta `GET https://chatgpt.com/backend-api/wham/usage`. Sem rede, usa o último registro de limites que o próprio Codex gravou em `sessions/**/rollout-*.jsonl`.
- Os tokens nunca saem do processo do supervisor, não vão para log nem para a interface.
- Os dois endpoints não são documentados publicamente e podem mudar; nesse caso a linha mostra "Cota indisponível agora" e o resto continua funcionando.
- Nada troca de conta sozinho: só uma conta ativa por serviço, escolhida pela pessoa com "Alternar".
