# Contas nativas Claude Code e Codex

Extensão pessoal de [theobarros22/AGENTES-MANEGER](https://github.com/theobarros22/AGENTES-MANEGER), integrada à **própria interface Antigravity Tools** na seção **Agentes**. Usa os CLIs oficiais e as assinaturas do titular, sem proxy Antigravity nem substituição do modelo solicitado.

## Uso

1. Abra a versão personalizada do Antigravity Tools e selecione **Agentes** no menu.
2. Escolha **Claude Code** ou **Codex / ChatGPT**. Cadastre um nome para cada conta.
3. Clique em **Entrar**, conclua o login no navegador oficial e use **Verificar login**. Repita para as outras contas.
4. Informe o modelo disponível na sua assinatura, a pasta de trabalho e a tarefa. Clique em **Executar com troca automática**.

É necessário Python 3.11+ e os CLIs oficiais instalados. O executável incorpora o código do supervisor; não é necessário instalar pacotes pip. A interface existente e as contas Antigravity continuam disponíveis.

## Comportamento e limites

- A rotação exige sinal reconhecido de esgotamento de assinatura em uma tentativa que falhou. Um `429` genérico, falha de rede ou login não basta. Um cliente que se recuperou e concluiu a tarefa não provoca troca.
- Trocas ocorrem somente entre contas do mesmo serviço e mantêm o identificador do modelo. Cada perfil é tentado uma vez por tarefa.
- O supervisor espera o processo terminar, verifica o UUID/transcript local e usa a retomada oficial na próxima conta. Só o transcript é copiado: nenhum token ou arquivo de autenticação.
- Sem histórico verificável, a retomada para com erro visível; o prompt original não é repetido automaticamente.
- Se todas as contas esgotarem, a tarefa para. Após a renovação, use **Liberar após renovar cota**. Não há consulta a APIs privadas de saldo ou reset.
- A troca funciona nas tarefas iniciadas na seção Agentes. Não injeta logins em Claude Desktop, ChatGPT, extensões ou janelas externas abertas do Codex.
- Não há garantia de execução exatamente uma vez de ferramentas. A retomada instrui o agente a verificar ações anteriores antes de repeti-las.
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
python native_agents/manager.py retry ID_DO_PERFIL
python -m unittest discover -s native_agents -p test_manager.py -v
```

`--data` ou `AGENTES_MANAGER_HOME` altera o diretório na CLI. `AGENTES_PYTHON` seleciona o interpretador no backend Rust. Testes cobrem processos reais simulados, isolamento, rotação, preservação de modelo, retomada, falhas de rede, timeout, stdin bloqueado, cancelamento, lock entre workers e a ponte JSON. O teste Rust `modules::native_agents::tests` exercita a persistência pela ponte real sem credenciais.

Testes offline não comprovam compatibilidade de todas as versões dos CLIs nem a retomada real entre assinaturas. Essa validação exige login manual do titular e testes autorizados. O módulo não tenta burlar limites ou permissões dos provedores.

Base original: [lbjlaq/Antigravity-Manager](https://github.com/lbjlaq/Antigravity-Manager). Licença e créditos preservados: CC BY-NC-SA 4.0. Uso pessoal.
