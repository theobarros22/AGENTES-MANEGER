# Estado do desenvolvimento — 10/12/2026

> **Atualização:** a rotação automática entre assinaturas descrita abaixo foi removida antes da mesclagem no `main`. Cada serviço tem uma conta ativa e a tarefa para quando o limite de uso acaba. Veja a revisão no fim de `specs/2026-12-10-native-accounts.md`.

## Objetivo e decisões do titular

- Uso pessoal, com contas próprias Claude e ChatGPT e seus modelos nativos.
- Desenvolver na própria ferramenta Antigravity Tools, no fork `theobarros22/AGENTES-MANEGER`.
- Nome visual escolhido explicitamente: **AGENTES MANEGER**, sem corrigir a grafia.
- Preservar o login dos clientes que já estão abertos e manter os dados de contas apenas no computador.

## Implementado no código

- Página **Agentes** integrada ao menu React/Tauri: perfis separados por serviço, login oficial, verificação de login, ativação/suspensão e tarefas supervisionadas.
- Supervisor Python padrão incorporado ao executável e executado pela ponte Rust, com rota administrativa autenticada equivalente para web/headless.
- Isolamento via `CLAUDE_CONFIG_DIR` / `CODEX_HOME`; bloqueio de chaves e gateways herdados; validação de configurações que substituem o provedor nativo.
- Rotação apenas após esgotamento reconhecido em tentativa malsucedida; preservação do serviço/modelo e retomada por UUID/transcript. Nenhum replay automático do prompt original.
- SQLite local privado, limite de saída, trava entre workers, cancelamento e timeout; árvore de processos Windows em Job Object próprio.
- Nome do aplicativo alterado em cabeçalho, traduções, janela, metadados e bandeja; atribuição original mantida na tela Sobre e licença preservada.
- Correção de um problema preexistente na compilação dos testes Rust em release: helper de consistência de quota passou a existir também sob `cfg(test)`, com asserções ativas. Produção release continua excluindo esse helper.

## Evidências já obtidas

- Suíte Python final: **26 testes executados; 25 aprovados e 1 de permissões POSIX ignorado no Windows**.
- TypeScript e Vite: builds de produção concluídos, incluindo a integração e o nome escolhido.
- Ponte Rust real: **1 teste aprovado**, criando e lendo um perfil temporário pelo supervisor. Os dois testes de consistência de quota antes impedidos pelo helper em release também passaram, individualmente.
- Primeiro build Rust de produção: concluído sem erros; metadados do executável mostram `AGENTES MANEGER`, versão base `5.0.6`.
- A verificação do primeiro executável mostrou que ele foi compilado antes das últimas correções do supervisor. **Esse primeiro binário não deve ser instalado como entrega final.**
- Revisão de código independente realizada. Corrigidos bloqueio de stdin grande, rotação após tentativa recuperada e permissões de diretórios existentes.
- CLIs oficiais instalados foram encontrados; perfis vazios de verificação permaneceram desconectados, sem herdar contas existentes. Nenhum login real foi automatizado.

## Em andamento neste checkpoint

- Recompilação final do executável em andamento após aprovação dos testes Rust; necessária para incorporar todas as correções finais do supervisor.
- O aplicativo original instalado continua disponível. A versão personalizada ainda não foi instalada.

## Próximos passos

1. Preservar a evidência aprovada do teste Rust `modules::native_agents::tests` e dos dois testes de consistência de quota.
2. Concluir a recompilação do executável com todo o supervisor final incorporado e confirmar que os bytes de `native_agents/manager.py` estão presentes no binário.
3. Preservar e verificar uma cópia de reversão do executável instalado; instalar a compilação final; ajustar os atalhos para o nome escolhido e manter a inicialização silenciosa com Windows.
4. Verificar visualmente a seção Agentes e o fluxo de cadastro na própria aplicação.
5. O titular deverá concluir o login oficial de cada perfil. A validação real de retomada entre assinaturas continua pendente até haver contas autenticadas; testes simulados não substituem essa evidência.

## Limites conhecidos

- A rotação funciona nas tarefas iniciadas na seção Agentes; não altera a autenticação de janelas externas Claude Desktop, ChatGPT ou Codex já abertas.
- Sem uma informação oficial de reset, perfis esgotados são liberados manualmente após a renovação.
- Aprovações nativas podem interromper uma execução não interativa; não há bypass de permissões.
- Login gráfico da ponte é habilitado no Windows. Em Linux/macOS, fazer login pela CLI do módulo no servidor.
- Atualizações/release assinado do fork ainda precisam de configuração própria; não foram publicados instaladores ou tags novos.
- Não foram incluídos no Git tokens, senhas, bancos locais, perfis, transcripts reais, caches ou binários de compilação.

## Reprodução

Dependências Windows: Node/npm, Rust MSVC, Visual Studio Build Tools, Windows SDK, CMake, LLVM/MSVC (evitar libclang do MinGW), NASM, Perl e Python 3.11+.

```powershell
npm ci --no-audit --no-fund
npm run build
python -m unittest discover -s native_agents -p test_manager.py -v
powershell -File scripts/build-windows-personal.ps1 -NasmPath C:\ferramentas\nasm.exe -RunBridgeTests
powershell -File scripts/build-windows-personal.ps1 -NasmPath C:\ferramentas\nasm.exe
```

As instruções de uso e as decisões detalhadas estão em `native_agents/README.md` e `docs/superpowers/specs/2026-12-10-native-accounts.md`.
