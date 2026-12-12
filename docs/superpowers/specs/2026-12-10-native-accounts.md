# AGENTES MANEGER: contas nativas pessoais

Objetivo autorizado: cadastrar contas próprias Claude e ChatGPT, executar os CLIs oficiais com seus modelos originais e alternar quando a assinatura informar esgotamento.

Implementação: seção Agentes integrada à interface React/Tauri existente, conforme esclarecimento do usuário em 10/12/2026. A interface reúne perfis, login oficial, tarefas e resultados. Ponte Rust executa o supervisor Python padrão embutido no binário, com JSON por stdin/stdout, comandos allowlisted e timeout. CLI e rota administrativa autenticada mantêm paridade para ambientes sem GUI. Sem bibliotecas novas. A versão estável instalada deve permanecer recuperável por backup antes da instalação personalizada.

Cada perfil tem diretório privado. Claude usa CLAUDE_CONFIG_DIR; Codex usa CODEX_HOME e autenticação ChatGPT. O módulo não importa, exibe ou exporta tokens, não altera a autenticação dos apps já abertos e não usa o proxy Antigravity. Login interativo é concluído pela pessoa no navegador oficial.

Tarefas supervisionadas usam a saída JSON dos CLIs oficiais. Somente eventos de erro de assinatura/cota reconhecidos permitem rotação dentro do mesmo serviço e com o mesmo modelo. 429 genérico, rede, login, erro de ferramenta e texto gerado pelo modelo não são classificados como esgotamento. Cada conta é tentada uma vez por passagem. Sem contas disponíveis, parar e mostrar o motivo. Sem informação de reset, exigir liberação explícita para tentar o perfil novamente.

Na rotação, o processo anterior deve terminar e seu transcript da sessão é copiado para o novo perfil antes da retomada nativa por UUID. Nunca copiar credenciais ou reenviar automaticamente o prompt original depois de uma sessão iniciada. Transcript ausente, múltiplo, grande demais ou inválido interrompe a retomada com erro visível. Preservação de histórico não garante execução exatamente uma vez de ferramentas; a retomada instrui o cliente a verificar o estado e evitar repetir ações concluídas.

Uma tarefa gerenciada por vez, lock entre processos, escrita transacional SQLite, cancelamento e tempo máximo de 60 minutos. Saída e eventos ficam apenas em disco local privado, com tamanho limitado. Somente processos iniciados pelo supervisor podem ser encerrados.

Limites explícitos: não troca contas em janelas externas já abertas de Claude Desktop, ChatGPT ou Codex. A troca vale para tarefas iniciadas no novo módulo. Não mede percentuais em APIs privadas. A validação real de login e de esgotamento depende de contas autenticadas pelo usuário; testes offline usam CLIs simulados com processos reais.

## Revisão de 10/12/2026: sem rotação entre assinaturas

A troca automática de conta ao esgotar o limite de uso foi removida antes da mesclagem no `main`. Contornar limites de uso com várias assinaturas contraria os termos da Anthropic e da OpenAI e arrisca o bloqueio das contas. Agora cada serviço tem uma conta ativa; ao receber o sinal de limite, a tarefa para com o estado `quota` e não copia transcripts entre perfis. Os parágrafos acima sobre rotação e retomada entre contas ficam como histórico e não descrevem mais o comportamento.
