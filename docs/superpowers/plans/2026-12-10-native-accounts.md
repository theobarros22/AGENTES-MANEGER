# Native Accounts Implementation Plan

**Goal:** instalar um gerenciador pessoal para Claude Code e Codex nativos com rotação por esgotamento confirmado.
**Architecture:** seção React integrada ao Antigravity Tools; ponte Rust, Python padrão em native_agents/, perfis isolados, SQLite, supervisor subprocess e CLI.
**Constraints:** mesmo serviço/modelo; não copiar tokens existentes; nenhum bypass de permissões; não alterar clientes abertos; nenhuma publicação de dados pessoais.

- [x] Testes primeiro: persistência de perfis, isolamento de ambiente, classificação de quota, falhas de rede/permissão, retomada por UUID, exaustão do pool, lock, cancelamento e tempo limite.
- [x] Implementar store e supervisor; executar unittest usando processos reais simulados.
- [x] Integrar página React, comando Tauri e rota admin ao mesmo store/supervisor; login oficial em console separado.
- [x] Testar criação e inspeção de perfis vazios com os CLIs instalados sem iniciar login ou gastar quota.
- [ ] Compilar a própria ferramenta, preservar rollback e instalar a versão personalizada; verificar nova seção e persistência. Abrir cadastro para login manual.
- [ ] Revisar diff e arquivos exportados; versionar somente código/testes/docs no fork, sem publicar até validação final.
