#!/usr/bin/env bash
# Demonstrates the P0 orchestration pilot through its normal entry point (admin API
# POST /api/orchestration, the same contract as the Tauri `orchestration_command`).
#
# Scenarios (docs/AGENTSROOM_ORCHESTRATION_PLAN.md §9, items 1–4):
#   1. a forced test failure sends the task back to correction even though the implementer
#      claims success;
#   2. local uncommitted changes in the implementer worktree do not reach the verification;
#   3. a new SHA after approval needs a new test and a new decision;
#   4. repeating the same confirmation produces a single transition.
#
# Usage: ORQ_URL=http://127.0.0.1:8045 ORQ_ADMIN_KEY=<admin password> scripts/orchestration-pilot-demo.sh
# Requires: bash, git, curl, python3. Uses a throwaway repository and a scripted test executor;
# no real CLI account or quota is used.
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
step() { printf '\n== %s\n' "$*"; }
expect() { if [ "$2" != "$3" ]; then echo "FALHOU: $1 (esperado '$3', obtido '$2')"; exit 1; fi; echo "ok: $1 = $2"; }
wait_stage() {
  for _ in $(seq 1 600); do
    view="$(api "{\"action\":\"get_task\",\"taskId\":\"$1\"}")"
    [ "$(field stage <<<"$view")" = "$2" ] && { printf '%s' "$view"; return; }
    sleep 0.1
  done
  echo "tempo esgotado esperando $2: $view" >&2; exit 1
}

step "Repositório de teste em $REPO"
mkdir -p "$REPO" && cd "$REPO"
git init -q -b main && echo 1 > value.txt && git add . \
  && git -c user.name=demo -c user.email=demo@local commit -qm base
BASE="$(git rev-parse HEAD)"

VERIFY='test "$(cat value.txt)" = 2 && echo "valor=$(cat value.txt)" > "$ORQ_EVIDENCE_DIR/result.txt"'
EXECUTOR='set -e
if [ "$ORQ_ATTEMPT" = 1 ]; then v=3; else v=2; fi
echo $v > value.txt && git add value.txt
git -c user.name=executor -c user.email=executor@local commit -qm "tentativa $ORQ_ATTEMPT"
if [ "$ORQ_ATTEMPT" != 1 ]; then echo 9 > value.txt; fi
printf "{\"summary\":\"valor ajustado para %s\",\"claimedStatus\":\"passed\"}" $v > "$ORQ_HANDOFF"'

PROJECT="$(python3 -c 'import json,sys; print(json.dumps({"action":"create_project","name":"Piloto demo","repoPath":sys.argv[1],"baseRef":"main","verifyCommand":sys.argv[2],"executorCommand":sys.argv[3]}))' "$REPO" "$VERIFY" "$EXECUTOR")"
PID="$(api "$PROJECT" | field id)"
TID="$(api "{\"action\":\"create_task\",\"projectId\":\"$PID\",\"title\":\"Ajustar valor para 2\"}" | field id)"
echo "projeto $PID, tarefa $TID"

step "Iniciar (duas vezes: uma transição)"
START="$(api "{\"action\":\"start\",\"taskId\":\"$TID\"}")"
expect "SHA base" "$(field worktree.baseSha <<<"$START")" "$BASE"
expect "início repetido" "$(api "{\"action\":\"start\",\"taskId\":\"$TID\"}" | field duplicate)" "true"
WT="$(field worktree.path <<<"$START")"

step "Cenário 1: teste forçado a falhar volta para correção"
V="$(wait_stage "$TID" fixing)"
expect "relato do implementador" "$(field currentDelivery.claimedStatus <<<"$V")" "passed"
expect "verificação medida" "$(field currentDelivery.check.status <<<"$V")" "failed"
expect "código de saída" "$(field currentDelivery.check.exitCode <<<"$V")" "1"
echo "motivo: $(field waitingReason <<<"$V")"

step "Nova tentativa (confirmada duas vezes)"
api "{\"action\":\"retry\",\"taskId\":\"$TID\",\"attempt\":1}" >/dev/null
expect "nova tentativa repetida" "$(api "{\"action\":\"retry\",\"taskId\":\"$TID\",\"attempt\":1}" | field duplicate)" "true"

step "Cenário 2: alteração local na worktree não contamina a verificação"
V="$(wait_stage "$TID" in_review)"
SHA2="$(field currentDelivery.headSha <<<"$V")"
expect "valor local na worktree" "$(cat "$WT/value.txt")" "9"
expect "verificação no checkout limpo" "$(field currentDelivery.check.status <<<"$V")" "passed"
expect "SHA testado" "$(field currentDelivery.check.testedSha <<<"$V")" "$SHA2"
echo "integridade: $(field currentDelivery.check.integrity <<<"$V")"

step "Cenário 4: a mesma aprovação três vezes gera uma transição"
APPROVE="{\"action\":\"decide\",\"taskId\":\"$TID\",\"sha\":\"$SHA2\",\"choice\":\"approve\",\"actor\":\"revisor\"}"
EV0="$(api "{\"action\":\"get_task\",\"taskId\":\"$TID\"}" | python3 -c 'import json,sys; print(len(json.load(sys.stdin)["events"]))')"
for i in 1 2 3; do api "$APPROVE" | field duplicate; done
EV1="$(api "{\"action\":\"get_task\",\"taskId\":\"$TID\"}" | python3 -c 'import json,sys; print(len(json.load(sys.stdin)["events"]))')"
expect "transições novas" "$((EV1 - EV0))" "1"

step "Cenário 3: commit novo depois da aprovação exige novo teste e nova decisão"
(cd "$WT" && git checkout -q -- value.txt && echo nota > NOTA.md && git add NOTA.md \
  && git -c user.name=demo -c user.email=demo@local commit -qm extra)
SHA3="$(git -C "$WT" rev-parse HEAD)"
echo "integrar SHA antigo: $(api "{\"action\":\"integrate\",\"taskId\":\"$TID\",\"sha\":\"$SHA2\",\"actor\":\"integrador\"}" | field error)"
api "{\"action\":\"deliver\",\"taskId\":\"$TID\",\"summary\":\"nota adicionada\"}" >/dev/null
V="$(wait_stage "$TID" in_review)"
expect "SHA testado após mudança" "$(field currentDelivery.check.testedSha <<<"$V")" "$SHA3"
expect "aprovação vigente (deve estar vazia)" "$(field approvedSha <<<"$V")" ""
api "{\"action\":\"decide\",\"taskId\":\"$TID\",\"sha\":\"$SHA3\",\"choice\":\"approve\",\"actor\":\"revisor\"}" >/dev/null
api "{\"action\":\"integrate\",\"taskId\":\"$TID\",\"sha\":\"$SHA3\",\"actor\":\"integrador\"}" >/dev/null
expect "integração repetida" "$(api "{\"action\":\"integrate\",\"taskId\":\"$TID\",\"sha\":\"$SHA3\",\"actor\":\"integrador\"}" | field duplicate)" "true"

step "Histórico"
api "{\"action\":\"get_task\",\"taskId\":\"$TID\"}" | python3 -c '
import json,sys; v=json.load(sys.stdin)
for e in v["events"]: print("#%3d %10s -> %-11s %s (%s)" % (e["seq"], e["from"], e["to"], e["reason"], e["actor"]))
print("etapa final:", v["stageLabel"])'
echo "Demonstração concluída. Repositório temporário: $REPO"
