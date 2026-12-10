# Contrato de configuração da borda HTTP

| Campo de `proxy` | Tipo | Padrão | Ambiente |
| --- | --- | --- | --- |
| `allow_lan_access` | booleano | `false` | No headless, `ABV_BIND_LOCAL_ONLY=true` mantém o loopback. `ABV_HOST` ou `--host` pode selecionar outro endereço. |
| `auth_mode` | `off`, `strict`, `all_except_health`, `auto` | `auto` | `ABV_AUTH_MODE` ou `AUTH_MODE`. `auto` exige autenticação na LAN, com exceção dos endpoints públicos de saúde. |
| `api_key` | texto | 32 bytes aleatórios codificados em Base64 URL-safe | `ABV_API_KEY` ou `API_KEY` no headless. |
| `admin_password` | texto de entrada ou vazio para limpar | sem entrada | `ABV_WEB_PASSWORD` ou `WEB_PASSWORD`. Um segredo do ambiente tem prioridade e fica em memória. |
| `admin_password_configured` | booleano de saída | `false` | Indica se o ambiente ou a configuração fornece a senha. |
| `cors_allowed_origins` | lista de origens HTTP(S) | `[]` | `ABV_CORS_ALLOWED_ORIGINS`, lista separada por vírgula. |
| `admin_max_body_bytes` | inteiro de 1 KiB a 16 MiB | 2 MiB | `ABV_ADMIN_MAX_BODY_BYTES`, em bytes. |

O gateway valida a configuração antes de abrir ou trocar um endereço. A LAN exige autenticação, uma chave com pelo menos 32 bytes e senha administrativa própria. O valor antigo de exemplo é recusado. O painel na mesma origem funciona com a lista CORS vazia. Origens adicionais precisam corresponder exatamente ao esquema, host e porta enviados pelo navegador. Alterações no limite de corpo ou nas origens CORS entram em vigor após reiniciar o aplicativo ou servidor.

A senha administrativa nova precisa ter entre 12 e 1024 bytes. `GET /api/config` e a resposta de gravação retornam somente `admin_password_configured`. O campo `admin_password`, quando omitido, preserva a credencial atual. A gravação recebe uma senha nova em texto e guarda apenas o hash Argon2id. Senhas antigas que não atendem à política atual são migradas para um hash Argon2id de uso local. O painel continua aceitando a senha em loopback e as outras configurações podem ser gravadas. Para ativar a LAN, substitua a senha anterior. O desktop e o painel validam a configuração contra os endereços que continuam em escuta antes de gravá-la. O CLI que chama o painel usa a senha fornecida por ambiente quando há um hash no arquivo.

O headless interativo apresenta uma senha gerada diretamente no terminal após a primeira gravação do hash. Serviços sem terminal recebem a senha pelo ambiente. A senha gerada não passa pelo sistema de logs. Em Docker, mantenha a porta do host restrita ao loopback e use `ABV_BIND_LOCAL_ONLY=false` no interior do container quando a ponte precisar alcançar o serviço.

O limite administrativo vale para extrações do corpo nas rotas `/api`. O limite de inferência `ABV_MAX_BODY_SIZE` permanece separado e protege o corpo após descompactação.

## Reversão

Antes de atualizar, guarde uma cópia local da configuração com acesso restrito. Para voltar à versão anterior, restaure essa cópia ou injete o segredo administrativo por ambiente. A versão anterior não verifica hashes Argon2id. Faça a reversão com o bind local até confirmar a configuração.
