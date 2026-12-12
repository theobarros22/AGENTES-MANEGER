//! "Comparar agentes": the same brief sent to 2–4 candidate agents.
//!
//! Each candidate is an ordinary pilot task with its own worktree, branch, delivery and
//! verification in a clean checkout of the delivered SHA. The comparison adds two things:
//! a side-by-side view (diff, measured check, cost in attempts and time) and a single winner
//! decision. Choosing the winner is the approval of that candidate's tested SHA; every other
//! open candidate becomes "Descartada". Integration then follows the normal pilot path and is
//! still refused if the winner's branch moves away from the approved SHA.
use super::*;
use std::collections::BTreeMap;

pub const MIN_CANDIDATES: usize = 2;
pub const MAX_CANDIDATES: usize = 4;

/// Parses the last line of `git diff --stat` ("3 files changed, 10 insertions(+), 2 deletions(-)").
fn shortstat(stat: &str) -> (u64, u64, u64) {
    let line = stat.lines().last().unwrap_or("");
    let mut out = (0, 0, 0);
    for part in line.split(',') {
        let part = part.trim();
        let n = part
            .split_whitespace()
            .next()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if part.contains("file") {
            out.0 = n;
        } else if part.contains("insertion") {
            out.1 = n;
        } else if part.contains("deletion") {
            out.2 = n;
        }
    }
    out
}

fn candidate_metrics(task: &Task) -> Value {
    let delivery = task.current_delivery();
    let (files, insertions, deletions) = delivery
        .map(|d| shortstat(&d.diff_stat))
        .unwrap_or((0, 0, 0));
    let check = delivery.and_then(|d| d.check.as_ref());
    json!({
        "attempts": task.attempt,
        "deliveries": task.deliveries.len(),
        "filesChanged": files,
        "insertions": insertions,
        "deletions": deletions,
        "checkStatus": check.map(|c| c.status),
        "checkDurationMs": check.map(|c| c.duration_ms),
        "testedSha": check.map(|c| c.tested_sha.clone()),
        "headSha": delivery.map(|d| d.head_sha.clone()),
    })
}

/// A candidate may win only with a passed check of its current delivery, in review.
fn eligible(task: &Task) -> bool {
    task.stage == Stage::InReview
        && task
            .current_delivery()
            .and_then(|d| d.check.as_ref().map(|c| (d, c)))
            .map(|(d, c)| c.status == CheckStatus::Passed && c.tested_sha == d.head_sha)
            .unwrap_or(false)
}

/// Lightweight view used by `list`.
pub fn comparison_summary(cmp: &Comparison, tasks: &[Task]) -> Value {
    let candidates: Vec<Value> = cmp
        .task_ids
        .iter()
        .filter_map(|id| tasks.iter().find(|t| &t.id == id))
        .map(|t| {
            json!({
                "taskId": t.id,
                "label": t.candidate_label,
                "stage": t.stage,
                "stageLabel": t.stage.label(),
                "eligible": eligible(t),
            })
        })
        .collect();
    let mut v = json!(cmp);
    v["candidates"] = json!(candidates);
    v["status"] = json!(comparison_status(cmp, tasks));
    v
}

fn comparison_status(cmp: &Comparison, tasks: &[Task]) -> &'static str {
    let of = |id: &String| tasks.iter().find(|t| &t.id == id);
    if let Some(w) = &cmp.winner {
        return match of(&w.task_id).map(|t| t.stage) {
            Some(Stage::Integrated) => "integrated",
            Some(Stage::Ready) => "winner_chosen",
            // The winner received a new delivery after the choice: it must be verified and
            // chosen again for that new SHA.
            _ => "winner_changed",
        };
    }
    let stages: Vec<Stage> = cmp
        .task_ids
        .iter()
        .filter_map(of)
        .map(|t| t.stage)
        .collect();
    if stages.iter().all(|s| *s == Stage::Queued) {
        "queued"
    } else if stages
        .iter()
        .any(|s| matches!(s, Stage::Running | Stage::Verifying | Stage::QuotaPaused))
    {
        "running"
    } else if cmp.task_ids.iter().filter_map(of).any(eligible) {
        "awaiting_choice"
    } else {
        "no_eligible"
    }
}

impl Orchestrator {
    fn comparison_idx(state: &State, id: &str) -> Result<usize, String> {
        state
            .comparisons
            .iter()
            .position(|c| c.id == id)
            .ok_or_else(|| format!("Comparação não encontrada: {id}"))
    }

    /// Creates one comparison and one queued task per candidate. With `start: true` every
    /// candidate starts right away, each in its own worktree from the same base SHA.
    pub(super) fn create_comparison(self: &Arc<Self>, p: &Value) -> Result<Value, String> {
        let project_id = req(p, "projectId")?.to_string();
        let title = req(p, "title")?.to_string();
        let brief = str_arg(p, "brief").unwrap_or("").to_string();
        let actor = str_arg(p, "actor").unwrap_or("operador").to_string();
        let raw = p
            .get("candidates")
            .and_then(Value::as_array)
            .ok_or("Campo obrigatório ausente: candidates")?;
        if !(MIN_CANDIDATES..=MAX_CANDIDATES).contains(&raw.len()) {
            return Err(format!(
                "Uma comparação precisa de {MIN_CANDIDATES} a {MAX_CANDIDATES} agentes (recebidos {})",
                raw.len()
            ));
        }
        let mut candidates: Vec<(String, String)> = vec![];
        for (i, c) in raw.iter().enumerate() {
            let label = str_arg(c, "label")
                .map(String::from)
                .unwrap_or_else(|| format!("Agente {}", (b'A' + i as u8) as char));
            if candidates
                .iter()
                .any(|(l, _)| l.eq_ignore_ascii_case(&label))
            {
                return Err(format!("Nome de agente repetido: {label}"));
            }
            let cmd = str_arg(c, "executorCommand").unwrap_or("").to_string();
            candidates.push((label, cmd));
        }
        let comparison = {
            let _ops = self.lock_ops();
            let mut state = self.lock_state();
            let id = new_id("cmp");
            let mut task_ids = vec![];
            for (label, cmd) in &candidates {
                let task = Self::insert_task(
                    &mut state,
                    &project_id,
                    format!("{title} · {label}"),
                    brief.clone(),
                    &actor,
                    Some((&id, label, cmd)),
                    None,
                )?;
                task_ids.push(task.id);
            }
            let comparison = Comparison {
                id,
                project_id,
                title,
                brief,
                task_ids,
                winner: None,
                created_by: actor.clone(),
                created_at: now(),
            };
            state.comparisons.push(comparison.clone());
            self.persist(&state)?;
            comparison
        };
        if p.get("start").and_then(Value::as_bool).unwrap_or(false) {
            self.start_comparison(&json!({"comparisonId": comparison.id, "actor": actor}))?;
        }
        self.get_comparison(&comparison.id)
    }

    /// Starts every queued candidate. Repeating it is harmless: `start` is idempotent per task.
    pub(super) fn start_comparison(self: &Arc<Self>, p: &Value) -> Result<Value, String> {
        let id = req(p, "comparisonId")?;
        let actor = str_arg(p, "actor").unwrap_or("operador");
        let task_ids = {
            let state = self.lock_state();
            state.comparisons[Self::comparison_idx(&state, id)?]
                .task_ids
                .clone()
        };
        let mut errors = vec![];
        for task_id in &task_ids {
            if let Err(e) = self.start(&json!({"taskId": task_id, "actor": actor})) {
                errors.push(format!("{task_id}: {e}"));
            }
        }
        if !errors.is_empty() {
            return Err(format!(
                "Nem todos os agentes iniciaram: {}",
                errors.join("; ")
            ));
        }
        self.get_comparison(id)
    }

    /// Side-by-side view: every candidate with its diff, measured check and log tails.
    pub(super) fn get_comparison(&self, id: &str) -> Result<Value, String> {
        let (cmp, tasks) = {
            let state = self.lock_state();
            let cmp = state.comparisons[Self::comparison_idx(&state, id)?].clone();
            (cmp, state.tasks.clone())
        };
        let mut candidates = vec![];
        let mut touched: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for task_id in &cmp.task_ids {
            let Some(task) = tasks.iter().find(|t| &t.id == task_id) else {
                continue;
            };
            if let Some(d) = task.current_delivery() {
                for f in &d.changed_files {
                    touched
                        .entry(f.clone())
                        .or_default()
                        .push(task.candidate_label.clone());
                }
            }
            let mut view = self.get_task(task_id)?;
            view["metrics"] = candidate_metrics(task);
            view["eligible"] = json!(eligible(task));
            candidates.push(view);
        }
        let mut v = comparison_summary(&cmp, &tasks);
        v["candidates"] = json!(candidates);
        // Files changed by more than one candidate: where their approaches really differ.
        v["sharedFiles"] = json!(touched
            .into_iter()
            .filter(|(_, who)| who.len() > 1)
            .map(|(file, who)| json!({"file": file, "candidates": who}))
            .collect::<Vec<_>>());
        Ok(v)
    }

    /// Chooses the winner: approval of that candidate's tested SHA, bound to the SHA, and
    /// discards the other open candidates. Idempotent per comparison + task + SHA.
    pub(super) fn pick_winner(&self, p: &Value) -> Result<Value, String> {
        let cmp_id = req(p, "comparisonId")?.to_string();
        let task_id = req(p, "taskId")?.to_string();
        let sha = req(p, "sha")?.to_string();
        let actor = req(p, "actor")?.to_string();
        let note = str_arg(p, "note").unwrap_or("").to_string();
        let key = str_arg(p, "idempotencyKey")
            .map(String::from)
            .unwrap_or_else(|| format!("pick:{cmp_id}:{task_id}:{sha}"));
        let _ops = self.lock_ops();
        if let Some(replay) = self.idempotent_replay(&key) {
            return Ok(replay);
        }
        let cmp = {
            let state = self.lock_state();
            state.comparisons[Self::comparison_idx(&state, &cmp_id)?].clone()
        };
        if !cmp.task_ids.contains(&task_id) {
            return Err("Esta tarefa não faz parte da comparação".into());
        }
        if let Some(w) = cmp.winner.as_ref().filter(|w| w.task_id != task_id) {
            return Err(format!(
                "A comparação já tem vencedor: {} (SHA {})",
                w.candidate_label,
                short(&w.sha)
            ));
        }
        let (task, branch_head) = self.task_with_head(&task_id)?;
        if task.stage != Stage::InReview {
            return Err(format!(
                "{} não está em revisão (etapa {})",
                task.candidate_label,
                task.stage.label()
            ));
        }
        let delivery = task.current_delivery().ok_or("Sem entrega para escolher")?;
        if delivery.head_sha != sha {
            return Err(format!(
                "A entrega atual de {} é o SHA {}; a escolha de {} não se aplica",
                task.candidate_label,
                short(&delivery.head_sha),
                short(&sha)
            ));
        }
        if !eligible(&task) {
            return Err("O vencedor precisa de verificação aprovada do mesmo SHA".into());
        }
        if branch_head.as_deref() != Some(sha.as_str()) {
            return Err(format!(
                "O branch de {} avançou para {}; registre uma nova entrega para testar esse commit",
                task.candidate_label,
                branch_head.as_deref().map(short).unwrap_or("?")
            ));
        }
        let decision = Decision {
            id: new_id("dec"),
            delivery_id: delivery.id.clone(),
            sha: sha.clone(),
            actor: actor.clone(),
            choice: Choice::Approve,
            note: note.clone(),
            idempotency_key: key.clone(),
            at: now(),
        };
        let mut state = self.lock_state();
        let idx = Self::task_idx(&state, &task_id)?;
        state.tasks[idx].decisions.push(decision.clone());
        let reason = format!(
            "{actor} escolheu {} como vencedor da comparação \"{}\" com o SHA {}",
            task.candidate_label,
            cmp.title,
            short(&sha)
        );
        Self::transition(
            &mut state,
            idx,
            Stage::Ready,
            &reason,
            &actor,
            Some(key.clone()),
        );
        let losers_reason = format!(
            "Descartada: {} venceu a comparação \"{}\" com o SHA {}",
            task.candidate_label,
            cmp.title,
            short(&sha)
        );
        for other in cmp.task_ids.iter().filter(|id| **id != task_id) {
            let Ok(i) = Self::task_idx(&state, other) else {
                continue;
            };
            if !matches!(state.tasks[i].stage, Stage::Integrated | Stage::Discarded) {
                Self::transition(
                    &mut state,
                    i,
                    Stage::Discarded,
                    &losers_reason,
                    &actor,
                    None,
                );
            }
        }
        let c = Self::comparison_idx(&state, &cmp_id)?;
        state.comparisons[c].winner = Some(Winner {
            task_id: task_id.clone(),
            candidate_label: task.candidate_label.clone(),
            sha: sha.clone(),
            decision_id: decision.id.clone(),
            actor,
            note,
            at: now(),
        });
        let response = json!({
            "duplicate": false,
            "decision": decision,
            "comparison": comparison_summary(&state.comparisons[c], &state.tasks),
            "task": task_view(&state.tasks[idx]),
        });
        state.idempotency.insert(key, response.clone());
        self.persist(&state)?;
        Ok(response)
    }
}

#[cfg(test)]
mod unit {
    use super::shortstat;

    #[test]
    fn parses_diff_stat_summary() {
        assert_eq!(
            shortstat(" a | 2 +-\n 2 files changed, 10 insertions(+), 3 deletions(-)\n"),
            (2, 10, 3)
        );
        assert_eq!(shortstat(" 1 file changed, 1 deletion(-)"), (1, 0, 1));
        assert_eq!(shortstat(""), (0, 0, 0));
    }
}
