# Avisos no celular

O AGENTES MANEGER manda para o seu celular o andamento das tarefas dos agentes (Central,
Orquestração, Comparar agentes e Equipes). Cada aviso traz só **status**: nome do projeto,
título da tarefa e o que aconteceu. Nunca vai código, diff, log, SHA completo ou senha.

Tela: **Central → Avisos no celular** (`/central?v=notify`).

![Tela de avisos](images/avisos-celular/02-teste-enviado.png)

![O que chega no celular (simulado)](images/avisos-celular/03-celular-simulado.png)

## Canais

| Canal | Custo | O que precisa |
|---|---|---|
| Telegram (bot seu) | grátis | conta no Telegram, 2 minutos no @BotFather |
| ntfy | grátis | app ntfy no celular, nenhum cadastro |
| WhatsApp | pago | veja a seção no fim; não implementado |

Dá para ligar os dois ao mesmo tempo. Cada um tem botão **Enviar teste**.

### Passo a passo: criar o bot do Telegram

1. No Telegram do celular, abra **@BotFather** (https://t.me/BotFather) e mande `/newbot`.
2. Escolha um nome (ex.: "Meus Agentes") e um usuário terminado em `bot`
   (ex.: `meus_agentes_teo_bot`).
3. O BotFather responde com o **token**, algo como `123456789:AAH...`. Copie.
4. Abra a conversa com o seu bot (o link vem na mesma mensagem) e mande `/start`.
   Sem isso o Telegram não deixa o bot escrever para você.
5. No app: **Central → Avisos no celular → Telegram**, cole o token e clique em
   **Descobrir**. O chat id aparece sozinho (é a conversa em que você mandou `/start`).
6. **Salvar** e depois **Enviar teste**. A mensagem "Teste do AGENTES MANEGER" chega no celular.
7. Ligue a chave geral **Avisos no celular** no topo da tela.

Se o teste falhar, a mensagem de erro diz o motivo sem mostrar o token: token errado,
`/start` não enviado, bot bloqueado ou Telegram fora do alcance da rede.

### Passo a passo: ntfy

1. Instale o app **ntfy** (Play Store, F-Droid ou App Store; https://ntfy.sh/app).
2. No AGENTES MANEGER, em **ntfy**, clique em **Gerar**: cria um tópico difícil de adivinhar.
   No ntfy.sh público, **quem souber o nome do tópico lê as mensagens**, por isso ele é
   guardado cifrado e só aparece o final na tela.
3. No app do celular, toque em **+** e assine o mesmo tópico.
4. **Salvar** e **Enviar teste**.

Servidor próprio ou tópico reservado: troque o endereço do servidor e informe o token de acesso.

## Quando avisa

| Evento | Quando | Padrão |
|---|---|---|
| Pronto para aprovar | verificação passou (e a equipe aprovou, se houver) | ligado |
| Agente esperando sua resposta | um agente abriu um cartão de pergunta; o aviso traz a pergunta e as opções, sem trechos de código | ligado |
| Verificação falhou | o teste no checkout limpo falhou (volta para correção ou bloqueia) | ligado |
| Parou por limite de uso | a assinatura do agente chegou ao limite; a tarefa não foi passada para outra conta | ligado |
| Agente parou com erro | o executor falhou ou a tarefa ficou bloqueada | ligado |
| Agente terminou | entregou e a verificação começou (vem logo antes do resultado) | desligado |

Proteções: o mesmo evento da mesma tarefa e tentativa só sai uma vez a cada 10 minutos, no
máximo 20 avisos por minuto, e a entrega roda numa thread própria (uma falha de rede não
atrasa nem trava a orquestração). Os últimos 30 envios ficam em "Últimos envios", sem o texto.

## Segurança

- Token do bot, tópico e token do ntfy são cifrados com a mesma chave das contas
  (`utils::crypto`, AES-256-GCM) em `<dados>/notifications/config.json`.
- O texto é montado a partir de campos conhecidos. O motivo bruto da transição não é usado,
  porque pode conter saída do executor. Título da tarefa e pergunta do agente passam por uma
  limpeza que remove blocos de código e esconde o que parece token ou chave.
- Erros de rede são mostrados sem a URL (a URL do Telegram contém o token).

## Headless / CLI

Mesmo contrato do comando Tauri `notifications_command` em `POST /api/notifications`
(ações `get`, `save`, `test`, `telegram_chats`, `history`).

Variáveis de ambiente (têm prioridade sobre a tela):

| Variável | Uso |
|---|---|
| `ABV_TELEGRAM_BOT_TOKEN`, `ABV_TELEGRAM_CHAT_ID` | Telegram sem passar pela tela |
| `ABV_NTFY_SERVER`, `ABV_NTFY_TOPIC`, `ABV_NTFY_TOKEN` | ntfy |
| `ABV_NOTIFY_EVENTS` | lista separada por vírgula: `ready_for_approval,waiting_user,verify_failed,quota,agent_failed,task_done` |
| `ABV_TELEGRAM_API_BASE` | outro servidor da API do Telegram (Bot API própria ou testes) |
| `ABV_NOTIFICATIONS_DIR` | outra pasta para a configuração |

## Testar sem credenciais

`scripts/notifications-mock.py` simula a API do Telegram e um servidor ntfy, e mostra em
`http://127.0.0.1:8099/` o que "chegou no celular". `scripts/notifications-demo.sh` configura
os dois canais, manda o teste, roda o piloto da orquestração e confere os avisos (instruções no
topo do script). Testes Rust: `cargo test --lib -- modules::notifications phone_notices`.

## Outros canais

Novo canal = um tipo que implementa `channels::Channel` (`id()` e `send()`) e um campo em
`config::Resolved`. Candidatos fáceis: Discord (webhook), e-mail (SMTP), Pushover.

### WhatsApp

A **WhatsApp Cloud API** oficial da Meta exige uma conta Meta Business verificada, um número
dedicado (não pode ser o seu número pessoal do app) e modelos de mensagem aprovados para
iniciar conversa; a Meta cobra por conversa iniciada pela empresa. Para uso pessoal isso é caro e
burocrático, por isso não foi implementado. Serviços não oficiais que automatizam o WhatsApp Web
violam os termos do WhatsApp e podem banir o número; não use.

Se um dia quiser: crie o app em developers.facebook.com, adicione o produto WhatsApp, gere um
token permanente de usuário de sistema, aprove um modelo (ex.: "status_tarefa") e implemente
`Channel` chamando `POST https://graph.facebook.com/v<versão>/<phone_number_id>/messages`.
