# Gerador de UI (integração do open-lovable)

O [open-lovable](https://github.com/firecrawl/open-lovable) (Firecrawl, licença MIT) é um app Next.js que gera e clona sites com IA. Esta página explica o que foi trazido para o AGENTES MANEGER, o que ficou de fora e por quê.

## O que foi integrado (primeiro passo)

Página **Gerador de UI** (`/ui-generator`, menu "Gerador de UI"):

- Você descreve a página e, opcionalmente, informa um **site de referência** para clonar o layout.
- O backend chama o **próprio gateway** (`POST /v1/chat/completions` em `127.0.0.1:<porta do proxy>`, com a chave do proxy), então a geração usa as contas e modelos que já estão no pool.
- O modelo devolve **um único HTML autocontido** (CSS e JS inline, sem CDN). A prévia roda num `<iframe sandbox="allow-scripts">` sem acesso ao app.
- Cada geração vira uma **versão** salva no navegador (até 20). Com uma versão aberta, o próximo pedido é um **refinamento** dessa versão, como no fluxo de edição do open-lovable.
- Copiar o HTML ou baixar o `.html` (diálogo nativo no app desktop, download no modo web).

Código:

| Parte | Arquivo |
| --- | --- |
| Backend (prompt, chamada ao gateway, extração do HTML, referência por URL) | `src-tauri/src/modules/ui_generator.rs` |
| Comando Tauri | `ui_generator_generate` (registrado em `src-tauri/src/lib.rs`) |
| Rota do modo web/headless | `POST /api/ui-generator/generate` (`src-tauri/src/proxy/server.rs`, protegida pela senha de admin) |
| Tela | `src/pages/UiGenerator.tsx`, `src/pages/uiGeneratorStore.ts` |
| Testes | `cargo test --lib ui_generator` e `npx tsx src/pages/__tests__/uiGeneratorStore.test.ts` |

## O que ficou de fora e o que exige conta paga

| Peça do open-lovable | Para que serve | Custo | Situação aqui |
| --- | --- | --- | --- |
| Firecrawl (`FIRECRAWL_API_KEY`) | Raspar o site de referência (markdown e screenshot) | Plano grátis com créditos limitados, depois pago | Trocado por download direto do HTML no backend, simplificado e cortado em 30 mil caracteres. Não renderiza JavaScript: sites que montam tudo no cliente (SPA) chegam quase vazios. |
| Vercel Sandbox ou E2B | Rodar um projeto Vite/React com `npm install` e servidor de desenvolvimento na nuvem | Pago por uso (E2B tem créditos iniciais; Vercel Sandbox cobra por tempo de CPU) | Trocado por prévia local em iframe de um HTML único. Sem build, sem pacotes npm. |
| Chaves de IA (Anthropic, OpenAI, Gemini, Groq ou Vercel AI Gateway) | Gerar o código | Pago por token | Trocado pelo gateway deste app. |
| Morph Fast Apply (`MORPH_API_KEY`) | Aplicar edições parciais rápido | Pago | Não usado: o refinamento reenvia o HTML inteiro. |

Licença: o open-lovable é MIT, compatível com este fork (CC BY-NC-SA 4.0). Nenhum arquivo dele foi copiado; o prompt e o fluxo foram reescritos a partir da ideia.

## Limites conhecidos

- Páginas grandes no refinamento gastam mais tokens (o HTML atual vai inteiro, até 120 mil caracteres).
- A prévia herda a CSP do app (`default-src 'self'`), por isso o prompt proíbe recursos externos. Fontes e imagens remotas não carregam.
- A busca da URL de referência aceita só `http`/`https`, mas não bloqueia endereços da rede local. Como o app é de uso pessoal e a rota exige a senha de admin, isso ficou aceito; revisar antes de expor o modo web em rede.
- O caminho completo com um modelo real não foi testado na nuvem (sem contas no pool). Foi testado: rota, autenticação até o gateway, erros e a tela.

## Próximos passos sugeridos

1. **Projeto multiarquivo (React + Vite) com prévia local**: gerar vários arquivos e rodar `npm create vite` + `vite` numa pasta do usuário, em vez de sandbox na nuvem. Combina com o executor do piloto de orquestração (PR #10), que já cuida de worktree e verificação.
2. **Ferramenta para os agentes**: expor o gerador como ação do piloto de orquestração ("gerar protótipo de tela") para que uma tarefa possa pedir um mock antes de codar.
3. **Streaming**: mostrar o HTML chegando (SSE do gateway) em vez de esperar a resposta inteira.
4. **Referência com JavaScript**: usar um navegador headless local (o Tauri já tem WebView) para renderizar SPAs antes de extrair o HTML, sem Firecrawl.

## Alternativa: rodar o open-lovable original apontando para este gateway

O open-lovable aceita `OPENAI_BASE_URL` e `ANTHROPIC_BASE_URL`. Dá para rodá-lo à parte com `OPENAI_BASE_URL=http://127.0.0.1:8045/v1` e a chave do proxy, mas ele continua exigindo Firecrawl e um sandbox (E2B ou Vercel), que são pagos.
