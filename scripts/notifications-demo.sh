#!/usr/bin/env bash
# Avisos no celular, de ponta a ponta, sem credenciais reais: configura Telegram e ntfy
# apontando para o simulador (scripts/notifications-mock.py), manda o teste, roda o piloto da
# orquestração e confere o que "chegou no celular".
#
# Uso (o servidor precisa ter sido iniciado com ABV_TELEGRAM_API_BASE=$MOCK/telegram):
#   python3 scripts/notifications-mock.py --port 8099 &
#   ABV_TELEGRAM_API_BASE=http://127.0.0.1:8099/telegram ABV_DATA_DIR=/tmp/abv \
#     ABV_MASTER_KEY=$(openssl rand -hex 32) ABV_WEB_PASSWORD=troque-esta-senha \
#     src-tauri/target/debug/antigravity-server --host 127.0.0.1 --port 8045 &
#   ORQ_URL=http://127.0.0.1:8045 ORQ_ADMIN_KEY=troque-esta-senha MOCK=http://127.0.0.1:8099 \
#     scripts/notifications-demo.sh
set -euo pipefail
URL="${ORQ_URL:-http://127.0.0.1:8045}"
KEY="${ORQ_ADMIN_KEY:?defina ORQ_ADMIN_KEY com a senha de administrador}"
MOCK="${MOCK:-http://127.0.0.1:8099}"
HERE="$(cd "$(dirname "$0")" && pwd)"

api() {
  curl -sS -X POST "$URL/api/notifications" \
    -H "Authorization: Bearer $KEY" -H 'Content-Type: application/json' --data-binary "$1"
}
step() { printf '\n== %s\n' "$*"; }

FAKE_TOKEN="123456789:AAH-simulado_nao_e_real_0123456789ab"

step "Descobrir o chat id pelo bot (getUpdates simulado)"
CHAT="$(api "{\"action\":\"telegram_chats\",\"bot_token\":\"$FAKE_TOKEN\"}" | python3 -c 'import json,sys; print(json.load(sys.stdin)["chats"][0]["id"])')"
echo "chat id: $CHAT"

step "Salvar Telegram + ntfy, ligar todos os eventos"
api "{\"action\":\"save\",\"enabled\":true,
      \"events\":{\"task_done\":true,\"ready_for_approval\":true,\"verify_failed\":true,\"waiting_user\":true,\"quota\":true,\"agent_failed\":true},
      \"telegram\":{\"bot_token\":\"$FAKE_TOKEN\",\"chat_id\":\"$CHAT\"},
      \"ntfy\":{\"server\":\"$MOCK/ntfy\",\"topic\":\"agentes-demo-k3j9x2\"}}" >/dev/null
if grep -rq "AAH-simulado\|agentes-demo-k3j9x2" "${ABV_DATA_DIR:-/tmp/abv}/notifications/config.json" 2>/dev/null; then
  echo "FALHOU: segredo em texto puro no disco"; exit 1
fi
echo "ok: segredos cifrados no disco"

step "Enviar teste"
api '{"action":"test"}' | python3 -c 'import json,sys; r=json.load(sys.stdin)["results"]; [print(x["channel"], "ok" if x["ok"] else x["error"]) for x in r]; sys.exit(0 if all(x["ok"] for x in r) else 1)'

step "Rodar o piloto da orquestração (falha, correção, aprovação)"
ORQ_URL="$URL" ORQ_ADMIN_KEY="$KEY" "$HERE/orchestration-pilot-demo.sh" >/tmp/notifications-demo-pilot.log
sleep 2

step "O que chegou no celular"
curl -sS "$MOCK/messages" > /tmp/notifications-demo-msgs.json
python3 - /tmp/notifications-demo-msgs.json <<'PY'
import json, sys
msgs = json.load(open(sys.argv[1], encoding="utf-8"))
for m in msgs:
    print("[%s] %s | %s" % (m["channel"], m["title"], m["body"].replace("\n", " | ")))
titles = [m["title"] for m in msgs if m["channel"] == "Telegram"]
need = ["Teste do AGENTES MANEGER", "Agente terminou", "Verificação falhou", "Pronto para aprovar"]
missing = [n for n in need if not any(n in t for t in titles)]
assert not missing, "faltou: %s" % missing
sent = json.dumps([m["title"] + m["body"] for m in msgs], ensure_ascii=False)
for banned in ["value.txt", "diff --git", "AAH-simulado", "SHA "]:
    assert banned not in sent, "vazou " + banned
print("\nok: avisos de status chegaram pelos dois canais, sem código nem segredo")
PY
