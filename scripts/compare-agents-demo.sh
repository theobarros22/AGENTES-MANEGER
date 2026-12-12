#!/usr/bin/env bash
# Demonstrates "Comparar agentes" through the normal entry point (admin API
# POST /api/orchestration, same contract as the Tauri `orchestration_command`).
#
# Three scripted agents receive the same request in separate worktrees:
#   - Agente A writes the right value;
#   - Agente B writes a wrong value and claims success (its check must fail);
#   - Agente C writes the right value with a larger diff.
# The script shows that the failed agent cannot win, that the winner is approved at the
# SHA that was verified, that the others are discarded once, and that integration stays
# bound to that SHA.
#
# Usage: ORQ_URL=http://127.0.0.1:8045 ORQ_ADMIN_KEY=<admin password> scripts/compare-agents-demo.sh
# Requires: bash, git, curl, python3. No real CLI account or quota is used.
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
wait_status() {
  for _ in $(seq 1 600); do
    view="$(api "{\"action\":\"get_comparison\",\"comparisonId\":\"$1\"}")"
    [ "$(field status <<<"$view")" = "$2" ] && { printf '%s' "$view"; return; }
    sleep 0.1
  done
  echo "tempo esgotado esperando $2: $view" >&2; exit 1
}

step "Repositório de teste em $REPO"
mkdir -p "$REPO" && cd "$REPO"
git init -q -b main && echo 1 > value.txt && git add . \
  && git -c user.name=demo -c user.email=demo@local commit -qm base

VERIFY='test "$(cat value.txt)" = 2 && echo "valor=$(cat value.txt)" > "$ORQ_EVIDENCE_DIR/result.txt"'
EXECUTOR='set -e
case "$ORQ_CANDIDATE" in
  "Agente B") v=3 ;;
  "Agente C") v=2; printf "# Valor\n\nO valor esperado é 2.\n" > VALOR.md ;;
  *) v=2 ;;
esac
echo $v > value.txt
git add -A
git -c user.name="$ORQ_CANDIDATE" -c user.email=agente@local commit -qm "$ORQ_CANDIDATE: valor $v"
printf "{\"summary\":\"%s gravou %s\",\"claimedStatus\":\"passed\"}" "$ORQ_CANDIDATE" $v > "$ORQ_HANDOFF"'

project="$(api "{\"action\":\"create_project\",\"name\":\"Demo comparar\",\"repoPath\":$(json_str "$REPO"),\"baseRef\":\"main\",\"verifyCommand\":$(json_str "$VERIFY"),\"executorCommand\":$(json_str "$EXECUTOR")}")"
PID="$(field id <<<"$project")"

step "Mesmo pedido para três agentes"
cmp="$(api "{\"action\":\"create_comparison\",\"projectId\":\"$PID\",\"title\":\"Ajustar valor\",\"brief\":\"value.txt deve conter 2\",\"start\":true,\"actor\":\"demo\",\"candidates\":[{\"label\":\"Agente A\"},{\"label\":\"Agente B\"},{\"label\":\"Agente C\"}]}")"
CMP="$(field id <<<"$cmp")"
A="$(field candidates.0.id <<<"$cmp")"; B="$(field candidates.1.id <<<"$cmp")"; C="$(field candidates.2.id <<<"$cmp")"
paths="$(python3 -c 'import json,sys; print(len({c["worktree"]["path"] for c in json.load(sys.stdin)["candidates"]}))' <<<"$cmp")"
expect "worktrees distintas" "$paths" 3

view="$(wait_status "$CMP" awaiting_choice)"
expect "Agente A verificação" "$(field candidates.0.currentDelivery.check.status <<<"$view")" passed
expect "Agente B relato" "$(field candidates.1.currentDelivery.claimedStatus <<<"$view")" passed
expect "Agente B verificação medida" "$(field candidates.1.currentDelivery.check.status <<<"$view")" failed
expect "Agente C arquivos" "$(field candidates.2.metrics.filesChanged <<<"$view")" 2
SHA_A="$(field candidates.0.currentDelivery.headSha <<<"$view")"
SHA_B="$(field candidates.1.currentDelivery.headSha <<<"$view")"
SHA_C="$(field candidates.2.currentDelivery.headSha <<<"$view")"
expect "SHA testado de A" "$(field candidates.0.currentDelivery.check.testedSha <<<"$view")" "$SHA_A"

step "Agente B não pode vencer; aprovar fora da comparação também é recusado"
out="$(api "{\"action\":\"pick_winner\",\"comparisonId\":\"$CMP\",\"taskId\":\"$B\",\"sha\":\"$SHA_B\",\"actor\":\"revisora\"}")"
echo "recusado: $out"
out="$(api "{\"action\":\"decide\",\"taskId\":\"$A\",\"sha\":\"$SHA_A\",\"choice\":\"approve\",\"actor\":\"revisora\"}")"
echo "recusado: $out"

step "Escolher Agente A três vezes"
for i in 1 2 3; do
  r="$(api "{\"action\":\"pick_winner\",\"comparisonId\":\"$CMP\",\"taskId\":\"$A\",\"sha\":\"$SHA_A\",\"actor\":\"revisora\"}")"
  echo "chamada $i: duplicate=$(field duplicate <<<"$r")"
done
view="$(api "{\"action\":\"get_comparison\",\"comparisonId\":\"$CMP\"}")"
expect "vencedor" "$(field winner.candidateLabel <<<"$view")" "Agente A"
expect "SHA do vencedor" "$(field winner.sha <<<"$view")" "$SHA_A"
expect "Agente B" "$(field candidates.1.stage <<<"$view")" discarded
expect "Agente C" "$(field candidates.2.stage <<<"$view")" discarded
out="$(api "{\"action\":\"pick_winner\",\"comparisonId\":\"$CMP\",\"taskId\":\"$C\",\"sha\":\"$SHA_C\",\"actor\":\"revisora\"}")"
echo "segundo vencedor recusado: $out"

step "Integração presa ao SHA aprovado"
api "{\"action\":\"integrate\",\"taskId\":\"$A\",\"sha\":\"$SHA_A\",\"actor\":\"integrador\"}" >/dev/null
view="$(api "{\"action\":\"get_comparison\",\"comparisonId\":\"$CMP\"}")"
expect "comparação" "$(field status <<<"$view")" integrated

echo
echo "Demonstração concluída. Comparação $CMP, vencedor Agente A no SHA ${SHA_A:0:10}."
