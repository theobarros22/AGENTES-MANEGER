#!/usr/bin/env bash
# Demonstrates "Equipes" through the normal entry point (admin API POST /api/orchestration,
# same contract as the Tauri `orchestration_command`).
#
# A team of three scripted agents works on one request:
#   - Implementador writes v1; the Revisor asks for v2 and the work goes back by itself;
#   - on attempt 2 the Implementador stops with a question (ask_user card) and continues
#     after the answer;
#   - the QA asks the user before testing, then tests the same SHA in its own clean checkout;
#   - the user's final approval is refused until every role approved that SHA.
#
# Usage: ORQ_URL=http://127.0.0.1:8045 ORQ_ADMIN_KEY=<admin password> scripts/team-demo.sh
# Requires: bash, git, curl, python3. No real CLI account or quota is used.
# KEEP_WAITING=1 stops at the QA question, to look at the card in the app.
set -euo pipefail

URL="${ORQ_URL:-http://127.0.0.1:8045}"
KEY="${ORQ_ADMIN_KEY:?defina ORQ_ADMIN_KEY com a senha de administrador}"
WORK="$(mktemp -d)"
REPO="$WORK/repo"

api() {
  curl -sS -X POST "$URL/api/orchestration" \
    -H "Authorization: Bearer $KEY" -H 'Content-Type: application/json' \
    --data-binary "$1"
}
field() { python3 -c 'import json,sys; v=json.load(sys.stdin)
for k in sys.argv[1].split("."):
    v = v[int(k)] if isinstance(v, list) else (v or {}).get(k)
print("" if v is None else (json.dumps(v) if isinstance(v,(dict,list,bool)) else v))' "$1"; }
json_str() { python3 -c 'import json,sys; print(json.dumps(sys.argv[1]))' "$1"; }
step() { printf '\n== %s\n' "$*"; }
expect() { if [ "$2" != "$3" ]; then echo "FALHOU: $1 (esperado '$3', obtido '$2')"; exit 1; fi; echo "ok: $1 = $2"; }
wait_stage() {
  for _ in $(seq 1 600); do
    view="$(api "{\"action\":\"get_team\",\"teamId\":\"$1\"}")"
    [ "$(field stage <<<"$view")" = "$2" ] && { printf '%s' "$view"; return; }
    sleep 0.1
  done
  echo "tempo esgotado esperando $2: $view" >&2; exit 1
}

step "Repositório de teste em $REPO"
mkdir -p "$REPO" && cd "$REPO"
git init -q -b main && echo v0 > value.txt && git add . \
  && git -c user.name=demo -c user.email=demo@local commit -qm base

DEV='set -e
if [ "$ORQ_ATTEMPT" = 1 ]; then echo v1 > value.txt; else
  case "$ORQ_ANSWERS" in
    *"R: b"*) echo v2-b > value.txt ;;
    *) printf "{\"question\":\"Qual sufixo uso na v2?\",\"options\":[\"a\",\"b\"]}" > "$ORQ_HANDOFF"; exit 0 ;;
  esac
fi
git add value.txt
git -c user.name=Implementador -c user.email=dev@local commit -qm "valor $(cat value.txt)"
printf "{\"summary\":\"value.txt = %s\",\"claimedStatus\":\"done\"}" "$(cat value.txt)" > "$ORQ_HANDOFF"'
REVIEWER='if grep -q v1 value.txt; then
  printf "{\"verdict\":\"request_changes\",\"notes\":\"v1 está desatualizado; use v2\"}" > "$ORQ_VERDICT"
else
  printf "{\"verdict\":\"approve\",\"notes\":\"Diff pequeno e correto\"}" > "$ORQ_VERDICT"
fi'
QA='case "$ORQ_ANSWERS" in
  *"R: sim"*) grep -q v2 value.txt && echo "QA: value.txt=$(cat value.txt)" ;;
  *) printf "{\"verdict\":\"ask_user\",\"question\":\"Posso testar com os dados de exemplo?\",\"options\":[\"sim\",\"não\"]}" > "$ORQ_VERDICT" ;;
esac'

project="$(api "{\"action\":\"create_project\",\"name\":\"Demo equipe\",\"repoPath\":$(json_str "$REPO"),\"baseRef\":\"main\",\"verifyCommand\":\"test -s value.txt\"}")"
PID="$(field id <<<"$project")"

step "Equipe Implementador → Revisor → QA"
team="$(api "{\"action\":\"create_team\",\"projectId\":\"$PID\",\"title\":\"Atualizar valor\",\"brief\":\"value.txt deve ter a versão 2\",\"start\":true,\"actor\":\"demo\",\"roles\":[{\"role\":\"dev\",\"executorCommand\":$(json_str "$DEV")},{\"role\":\"reviewer\",\"executorCommand\":$(json_str "$REVIEWER")},{\"role\":\"qa\",\"label\":\"QA\",\"executorCommand\":$(json_str "$QA")}]}")"
TEAM="$(field id <<<"$team")"; TASK="$(field taskId <<<"$team")"

view="$(wait_stage "$TEAM" waiting_user)"
expect "Revisor pediu ajustes na tentativa 1" "$(field runs.0.status <<<"$view")" requested_changes
expect "trabalho voltou ao implementador (tentativa)" "$(field attempt <<<"$view")" 2
Q1="$(field task.questions.0.id <<<"$view")"
expect "pergunta do implementador" "$(field task.questions.0.askedBy <<<"$view")" Implementador

step "Usuário responde b"
api "{\"action\":\"answer_question\",\"taskId\":\"$TASK\",\"questionId\":\"$Q1\",\"answer\":\"b\",\"actor\":\"demo\"}" >/dev/null
view="$(wait_stage "$TEAM" waiting_user)"
SHA="$(field headSha <<<"$view")"
expect "Revisor aprovou o novo SHA" "$(field pipeline.1.status <<<"$view")" approved
expect "QA perguntou sobre o mesmo SHA" "$(field task.questions.1.sha <<<"$view")" "$SHA"
Q2="$(field task.questions.1.id <<<"$view")"
refused="$(api "{\"action\":\"decide\",\"taskId\":\"$TASK\",\"sha\":\"$SHA\",\"choice\":\"approve\",\"actor\":\"demo\"}")"
echo "aprovação antes do QA: $refused"
[ "${KEEP_WAITING:-0}" = 1 ] && { echo "Parado na pergunta do QA (equipe $TEAM)"; exit 0; }

step "Usuário responde sim; QA testa o SHA"
api "{\"action\":\"answer_question\",\"taskId\":\"$TASK\",\"questionId\":\"$Q2\",\"answer\":\"sim\",\"actor\":\"demo\"}" >/dev/null
view="$(wait_stage "$TEAM" in_review)"
expect "QA aprovou" "$(field pipeline.2.status <<<"$view")" approved
expect "SHA testado = SHA revisado" "$(field task.currentDelivery.check.testedSha <<<"$view")" "$SHA"

step "Aprovação final do usuário no SHA $SHA"
ok="$(api "{\"action\":\"decide\",\"taskId\":\"$TASK\",\"sha\":\"$SHA\",\"choice\":\"approve\",\"actor\":\"demo\"}")"
expect "tarefa pronta para integrar" "$(field task.stage <<<"$ok")" ready
expect "SHA aprovado" "$(field task.approvedSha <<<"$ok")" "$SHA"
echo; echo "Demonstração concluída."
