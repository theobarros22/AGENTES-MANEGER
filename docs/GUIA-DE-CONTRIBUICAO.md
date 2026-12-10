# Guia de desenvolvimento do AGENTES MANEGER

O AGENTES MANEGER é um fork do Antigravity Tools. O frontend usa React e TypeScript, o aplicativo desktop usa Tauri e Rust, e o supervisor de perfis usa Python 3.11 ou superior. A implementação deste guia está na branch `codex/native-agent-accounts`.

## Onde trabalhar

| Área | Arquivos de entrada | Comportamento |
| --- | --- | --- |
| Contas conectadas | [Dashboard](../src/pages/Dashboard.tsx), [cards](../src/components/dashboard/AgentAccountsOverview.tsx) | Mostra perfis de Antigravity, Claude Code e Codex, com estado e acesso à gestão. |
| Perfis nativos | [Página Agentes](../src/pages/NativeAgents.tsx), [supervisor](../native_agents/manager.py), [ponte Tauri](../src-tauri/src/modules/native_agents.rs) | Usa as CLIs oficiais e separa seus diretórios de configuração por perfil. A troca supervisionada preserva serviço, modelo e sessão quando há transcript para retomar. |
| NVIDIA | [Página Provedores de API](../src/pages/NvidiaProvider.tsx), [supervisor](../native_agents/manager.py) | Cadastra chaves no aplicativo Windows, testa a conexão, sugere modelos e executa uma tarefa textual com o modelo selecionado. |
| Gateway HTTP | [Servidor Rust](../src-tauri/src/proxy/server.rs) | Serve o proxy e as operações administrativas. As operações de chave NVIDIA desta versão são exclusivas da ponte desktop. |

Os testes de perfis nativos ficam em `native_agents/test_manager.py`. Os testes da NVIDIA ficam em `native_agents/test_nvidia_provider.py`. O supervisor Python é incorporado ao binário Rust na compilação. Mudanças nele exigem recompilar o aplicativo para chegarem ao desktop.

## Preparar e verificar no Windows

Instale Python 3.11+, Node.js 20.19+ ou 22.12+, Rust com toolchain MSVC, Visual Studio Build Tools com C++, Windows SDK, CMake, LLVM/Clang, NASM e Perl. Para testar perfis reais, instale as CLIs oficiais Claude Code e Codex.

```powershell
git clone --branch codex/native-agent-accounts https://github.com/theobarros22/AGENTES-MANEGER.git
cd AGENTES-MANEGER
npm ci --no-audit --no-fund
python -B -m unittest discover -s native_agents -p "test*.py" -v
npm run build
powershell -NoProfile -File scripts/build-windows-personal.ps1 -NasmPath C:\ferramentas\nasm.exe -RunBridgeTests
powershell -NoProfile -File scripts/build-windows-personal.ps1 -NasmPath C:\ferramentas\nasm.exe
```

Troque o caminho do NASM pelo instalado na sua máquina. Alterações apenas visuais podem ser trabalhadas com `npm run dev`. Login, armazenamento de chaves e teste de conexão precisam da ponte Tauri. Use `npm run tauri dev` para verificar os fluxos com o aplicativo desktop ou abra o executável da compilação pessoal a partir de `src-tauri/target/release`. Use perfis de teste e preserve uma cópia do executável anterior antes de atualizar uma instalação.

## Testar a NVIDIA

No dashboard, abra **Provedores de API**, cadastre uma chave NVIDIA e escolha **Testar conexão**. O teste consulta `GET /v1/models`. Para testar inferência, escolha um modelo e execute uma tarefa curta. A resposta aparece conforme chega. Selecione **Mostrar raciocínio quando o modelo disponibilizar** para exibir o campo `reasoning_content` em uma área própria. Ao concluir, o painel mostra o modelo, o nome da chave que respondeu e a quantidade de trocas.

O supervisor chama `POST /v1/chat/completions` no host oficial `integrate.api.nvidia.com`. Quando recebe HTTP 429, respeita `Retry-After` quando disponível ou pausa a chave por 60 segundos. A tentativa seguinte usa a próxima chave disponível e reaproveita o mesmo identificador do modelo. Falhas de autenticação, de rede e outras respostas HTTP encerram a tentativa. Se a transmissão for interrompida, o painel mantém o texto parcial. O gerenciador não reenvia uma resposta já iniciada. Um 429 também pode refletir saturação compartilhada da NVIDIA, caso em que trocar de chave pode não resolver.

Use a suíte simulada para reproduzir a troca com segurança. Ela verifica o catálogo, a ordem de tentativa, o modelo preservado, a pausa persistida e a ausência de troca em outros erros. A conexão e uma resposta sem streaming do Nemotron foram verificadas com uma chave cadastrada. Em uma validação manual da troca, evite esgotar cotas de propósito.

## Dados locais

O aplicativo guarda dados de perfis em `%LOCALAPPDATA%\AGENTES-MANEGER\data`. O SQLite leva apenas o valor cifrado da chave NVIDIA com DPAPI do usuário Windows. A interface lista metadados e nunca devolve a chave cadastrada. Mantenha fora do Git chaves de API, perfis de CLI, bancos, transcripts, logs privados, arquivos `.env`, instaladores e binários. Para reproduzir um problema, use valores e respostas sintéticos.

## Estado das entregas

- O dashboard com os três cards foi compilado, instalado e conferido no Windows. A integração NVIDIA veio depois. A validação de troca real entre chaves continua pendente.
- Foi confirmada uma execução real em Claude Code com Sonnet. A rotação entre perfis foi testada com limites simulados. A troca por esgotamento real continua pendente.
- As mudanças de segurança têm revisão separada. A versão de perfis nativos ainda precisa da integração dessas branches antes de uma entrega conjunta. [Infra e Docker](https://github.com/theobarros22/AGENTES-MANEGER/pull/1) · [Privacidade dos logs](https://github.com/theobarros22/AGENTES-MANEGER/pull/2) · [Criptografia OAuth](https://github.com/theobarros22/AGENTES-MANEGER/pull/3) · [Gateway e autenticação](https://github.com/theobarros22/AGENTES-MANEGER/pull/4)

## Próxima contribuição

Crie uma branch a partir da implementação correspondente, preserve a separação entre perfis nativos e chaves de serviço, execute os testes da área e inclua no PR as verificações feitas, os cenários ainda pendentes e como reverter a alteração. A documentação histórica dos perfis nativos permanece disponível para consulta. [Checkpoint histórico](superpowers/native-accounts-status.md)
