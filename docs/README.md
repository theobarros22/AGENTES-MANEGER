# Documentation index

This folder contains developer-focused documentation (architecture, implementation details, and validation steps).

## Fork roadmap
- [`docs/PLANO_DE_ACAO.md`](PLANO_DE_ACAO.md) — plano de ação do AGENTES-MANEGER: estado atual, PRs pendentes, tarefas priorizadas, decisões em aberto e como contribuir (pt-BR).

## Proxy
- [`docs/proxy/auth.md`](proxy/auth.md) — proxy authorization modes, expected client behavior, and implementation pointers.
- [`docs/proxy/accounts.md`](proxy/accounts.md) — account lifecycle in the proxy pool (including auto-disable on `invalid_grant`) and UI behavior.

## z.ai (GLM) integration
- [`docs/zai/implementation.md`](zai/implementation.md) — end-to-end “what’s implemented” and how to validate it.
- [`docs/zai/mcp.md`](zai/mcp.md) — MCP endpoints exposed by the proxy (Search / Reader / Vision) and upstream behavior.
- [`docs/zai/provider.md`](zai/provider.md) — Anthropic-compatible passthrough provider details and dispatch modes.
- [`docs/zai/vision-mcp.md`](zai/vision-mcp.md) — built-in Vision MCP server protocol and tool implementations.
- [`docs/zai/notes.md`](zai/notes.md) — research notes, constraints, and future follow-ups (budget/usage, additional endpoints).

## Agent Integrations
- [Central: projetos, conversas e conexões (pt-BR)](CENTRAL.md) — página única para pedir aos modelos, abrir projetos e logar no GitHub.
- [Avisos no celular (pt-BR)](AVISOS_CELULAR.md) — status das tarefas dos agentes por Telegram ou ntfy; passo a passo para criar o bot.
- [AgentsRoom research and AGENTES-MANEGER orchestration plan (pt-BR)](AGENTSROOM_ORCHESTRATION_PLAN.md) — implementation reference for project queues, worktrees, verified handoffs, and review.
- [Gerador de UI (integração do open-lovable, pt-BR)](GERADOR_DE_UI.md) — página que gera e clona interfaces usando o gateway local, o que exige conta paga e próximos passos.
- [REA nos agentes do projeto (pt-BR)](REA.md) — servidor MCP de engenharia reversa registrado em `.mcp.json`, requisitos e uso responsável.
- [`docs/jeikcode_integration.md`](jeikcode_integration.md) — JeikCode integration guide, one-click synchronization, configuration options, and KV-cache optimization.
