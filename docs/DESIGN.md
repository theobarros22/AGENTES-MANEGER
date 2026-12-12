# Design do frontend

Este documento é a referência visual do AGENTES MANEGER. Toda tela nova ou alterada segue estas regras, e qualquer agente (Claude Code, Codex, Antigravity) deve lê-lo antes de mexer em `src/`.

A direção foi definida com o **unslop**, skill de design criada por Damir Sokolovsky ([@heydamir](https://x.com/heydamir)), disponível em <https://github.com/heydamir/unslop> sob licença [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Este documento é uma adaptação das regras e tokens dessa skill para este produto. Os tons escuros usam como âncora o esquema escuro padrão do [Dark Reader](https://github.com/darkreader/darkreader) (fundo `#181a1b`, texto `#e8e6e3`); nenhum código dele foi copiado.

## Direção

- **Produto.** Um gateway local que junta as suas contas de IA e entrega as requisições de Claude Code, Codex e outros clientes para a conta com cota disponível.
- **Caráter.** Exato, sóbrio, de plantão.
- **Mundo.** Sala de controle à noite: painéis escuros, instrumentos de leitura, sinais que acendem só quando algo muda.
- **Momentos.** A capacidade de modelos do pool (Gemini, Claude e GPT) no Painel: números grandes e barras finas desenhadas com cuidado. Todo o resto fica quieto.
- **Assinatura.** O ponto de status vivo (`.live-dot`) ao lado do que está realmente em serviço, como a conta ativa quando o proxy tem contas online. Nunca pulsa e não aparece em nada que não seja ao vivo.

## Tema

O tema **escuro é o padrão** (instalações novas, configuração sem tema e o boot do `index.html`). Quem já escolheu `system` ou `light` continua com a escolha.

## Cores

Os tokens ficam em `tailwind.config.js`.

| Papel | Escuro | Claro |
| --- | --- | --- |
| Fundo da página | `night-950` `#181a1b` | `night-50` `#f6f6f5` |
| Cartão | `night-900` `#1e2022` | `#ffffff` |
| Elevado (linha ativa, input, botão secundário) | `night-800` `#26292b` | `night-50` / `night-100` |
| Linha fina (borda) | `white/[0.08]` | `night-950/[0.08]` |
| Texto primário | `night-50` / `#e8e6e3` | `night-950` |
| Texto secundário | `night-400` | `night-600` |
| Texto apagado e ícones | `night-500` | `night-500` |
| Acento (ação principal, seleção, o número que importa) | `signal-400` | `signal-600` |
| Positivo / atenção / negativo | `#4cc38a` / amber / `#e5484d` | `#16a34a` / amber / `#dc2626` |

- Todas as famílias neutras do Tailwind (`gray`, `slate`, `zinc`, `neutral`, `stone`) apontam para a rampa `night`. Assim o código antigo já herda a paleta.
- Todas as cores decorativas que competiam entre si (`blue`, `sky`, `cyan`, `teal`, `indigo`, `violet`, `purple`, `fuchsia`, `pink`) apontam para o único acento `signal`. Verde, âmbar e vermelho mantêm o significado de status.
- Em código novo use `night-*` e `signal-*` diretamente.
- Proibido: gradiente entre matizes, texto em gradiente, brilho colorido (`shadow-[0_0_...rgba(cor)]`), manchas de cor atrás do conteúdo, bordas neon.
- Profundidade no escuro vem de degraus de superfície e linhas finas, não de sombra. Um destaque de topo `inset 0 1px 0 rgba(255,255,255,0.06)` é permitido em superfícies elevadas.

## Tipografia

- Geist para a interface e Geist Mono para números e metadados, empacotadas localmente (`@fontsource-variable/*`, OFL-1.1), então o app funciona offline.
- Pesos 400 e 500, 600 só para ênfase rara. `font-bold`, `font-extrabold` e `font-black` foram limitados a 600 no tema.
- Hierarquia por tamanho e cor: título de página 28px/500, número de cartão 32px/500, número principal 56px/400 com `-0.03em`, corpo 13 a 15px, metadados 12px.
- Números sempre com `tabular-nums` e um único formato por tela.
- Sem rótulos em caixa alta com espaçamento largo em telas novas. O tema reduz `tracking-wider` e `tracking-widest` para o código antigo.

## Espaçamento e forma

- Tudo na grade de 4px. Página com 24px nas bordas, 24px entre seções, 16px entre cartões.
- Raios: controles 8 a 10px, cartões 16px, keycaps 4px. Raio interno = externo menos o padding.
- Controles com 36px de altura (`h-9`), segmentados com 32 a 36px.

## Componentes

- **Botão principal.** Um por tela, no acento. No Painel é a troca recomendada em "Melhores contas".
- **Botão secundário.** Superfície elevada com linha fina e texto primário.
- **Controle segmentado.** Trilho `night-100/60` ou `night-900` com linha fina; opção ativa é um degrau de superfície, nunca uma cor própria por opção.
- **Cartões de número.** Rótulo, número grande e uma linha de contexto. Sem ícones coloridos, mini gráficos ou selos brilhantes.
- **Cotas.** Barras finas; cheias normais em neutro, só atenção e erro ganham cor.
- **Selos de plano.** Texto mono quieto com borda fina (`ULTRA`, `PRO`), sem gradiente nem ícone.
- **Atalhos e códigos curtos.** Classe `.keycap`.
- **Foco.** Anel de 2px no acento via `:focus-visible` global.

## Movimento

- Uma curva: `cubic-bezier(0.22, 1, 0.36, 1)`. Hover 120 a 180ms, entrada de página 300ms com 6px de subida.
- Anime só cor, fundo, borda, opacidade e transform. Sem `transition-all`, sem `hover:scale` em cartões, sem `animate-pulse` em algo que não esteja ao vivo.

## Como usar o unslop neste repositório

- **Claude Code.** O arquivo `.claude/settings.json` registra o marketplace `heydamir/unslop` e ativa o plugin `unslop@heydamir`. Ao abrir o projeto, aceite instalar o plugin e peça, por exemplo, `/unslop a página Contas`. A skill audita a tela, propõe a direção e corrige em passes; neste projeto a direção acima já está decidida, então peça para seguir este documento.
- **Codex.** `$skill-installer install https://github.com/heydamir/unslop/tree/main/skills/unslop`, depois `$unslop` com o nome da tela.

## Estado da aplicação

| Área | Estado |
| --- | --- |
| Tokens, fontes, tema escuro padrão, foco, fundo | Feito |
| Contas: abas Antigravity / Claude Code / Codex com a mesma linha e as mesmas barras de cota; Painel com "Contas conectadas" | Feito |
| Painel (`src/pages/Dashboard.tsx`, `components/dashboard/*`) | Feito |
| Barras de cota (`components/accounts/GroupQuotaCard.tsx`, usadas em Contas e no mini painel) | Feito |
| Menu superior (`components/navbar/*`) | Pendente: aguarda a PR #7, que reescreve o menu |
| Contas, Proxy da API, Configurações, Estatísticas, Registros | Herdam os tokens; passes de detalhe pendentes |
| Páginas novas das PRs #5 (Agentes) e #10 (Orquestração) | Herdam os tokens ao mesclar; precisam de um passe seguindo este documento |

---

Direção e regras adaptadas do unslop por Damir Sokolovsky ([@heydamir](https://x.com/heydamir)), CC BY 4.0, <https://github.com/heydamir/unslop>.
