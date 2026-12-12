# REA nos agentes do projeto

O [REA (Reverse Engineer Anything)](https://github.com/morluto/rea), licença MIT, é um servidor MCP e uma CLI que dão a um agente de código ferramentas de engenharia reversa: leitura estática de apps JavaScript/Electron (inclusive `.asar`), binários nativos (via Ghidra, Hopper ou IDA), assemblies .NET, APKs e sites. Cada conclusão vem com a evidência (arquivo, endereço, hash) e as limitações.

## Como os agentes recebem o REA

O arquivo `.mcp.json` na raiz registra o servidor `rea` para qualquer sessão do Claude Code aberta neste repositório (local ou na nuvem). O Claude Code pede aprovação do servidor na primeira vez. A versão fica fixada em `rea-agents@7.0.0`, a mesma do `mcp.json` oficial do projeto. Para atualizar, troque a versão aqui depois de ler o changelog.

Requisitos: Node.js 22.23 ou mais novo. Para binários nativos, um motor de análise: Ghidra (gratuito, defina `GHIDRA_INSTALL_DIR`), Hopper ou IDA (pagos, opcionais). A análise de apps Electron/JavaScript funciona sem nenhum motor.

Sem MCP, a mesma coisa roda pela CLI:

```bash
npx -y rea-agents@7.0.0 doctor            # diz o que está pronto e o que falta
npx -y rea-agents@7.0.0 analyze-javascript-application <pasta-ou-app.asar> \
  --semantic-analysis structure-only --detail summary --evidence_output evidencia.json
```

## Uso responsável

Usamos o REA para entender como um programa funciona e desenhar a nossa própria versão. Não copiamos código ou assets protegidos para o AGENTES-MANEGER, e não usamos o REA para contornar licenças, DRM, autenticação ou políticas de provedores de IA. O [aviso do próprio REA](https://github.com/morluto/rea/blob/main/DISCLAIMER.md) proíbe esses usos. Confira também a licença do programa analisado.
