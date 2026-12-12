//! "Equipes": one task handed from agent to agent, each with a role.
//!
//! Role 0 is the implementer (dev). It works in the task worktree and its delivery is verified
//! in a clean checkout of the delivered SHA, exactly like any pilot task. When that check
//! passes, the SHA goes to the reviewer/QA roles, one after the other. Each role works in its
//! own clean, detached, read-only checkout of the *same* SHA and gives a verdict:
//!
//! - `approve`: the next role gets the SHA; after the last one the user reviews it.
//! - `request_changes`: the work goes back to the implementer with the notes (automatic next
//!   attempt when `autoHandoff` is on, still bounded by the project's attempt limit).
//! - `ask_user`: the team pauses on an ask_user card until the user answers; the same role then
//!   resumes on the same SHA with the answer.
//!
//! The agents never approve for the user: the final approval is still the user's `decide`,
//! bound to the tested SHA, and it is refused unless every role approved that same SHA.
//! A new delivery supersedes every verdict given for the previous SHA.
use super::*;
use std::collections::BTreeSet;

pub const MIN_ROLES: usize = 2;
pub const MAX_ROLES: usize = 4;
const ROLE_KINDS: [&str; 2] = ["reviewer", "qa"];
const MAX_PROMPT_DIFF: usize = 60_000;

/// Normalizes an executor command the same way tasks do (`test:` / `native:` / `external`).
fn normalize_executor(command: &str, allow_external: bool) -> Result<String, String> {
    let command = command.trim();
    if command.is_empty() {
        return Err("Informe o comando ou o agente nativo deste papel".into());
    }
    if command == "external" {
        return if allow_external {
            Ok("external".into())
        } else {
            Err("Só o implementador pode ser um executor externo".into())
        };
    }
    if let Some(spec) = command.strip_prefix("native:") {
        let spec = native::parse(spec)?;
        return Ok(format!("native:{}:{}", spec.provider, spec.model));
    }
    Ok(format!("test:{command}"))
}

fn default_label(role: &str) -> &'static str {
    match role {
        "dev" => "Implementador",
        "reviewer" => "Revisor",
        _ => "QA",
    }
}

/// `{"question": "...", "options": [...]}` (or `askUser: {...}`) in an implementer handoff.
pub fn question_from(handoff: &Value) -> Option<(String, Vec<String>)> {
    let src = handoff.get("askUser").unwrap_or(handoff);
    let question = src.get("question").and_then(Value::as_str)?.trim();
    if question.is_empty() {
        return None;
    }
    let options = src
        .get("options")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|o| !o.is_empty())
                .take(4)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    Some((question.to_string(), options))
}

/// Answered questions of the task, fed back to the agents ("P: … / R: …").
pub fn answers_text(task: &Task) -> String {
    task.questions
        .iter()
        .filter_map(|q| {
            q.answer
                .as_ref()
                .map(|a| format!("P ({}): {}\nR: {}", q.asked_by, q.question, a))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Every open ask_user card, for the cards shown on top of the page.
pub fn open_questions(tasks: &[Task]) -> Value {
    json!(tasks
        .iter()
        .filter(|t| t.stage == Stage::WaitingUser)
        .filter_map(|t| t.open_question().map(|q| (t, q)))
        .map(|(t, q)| {
            let mut v = json!(q);
            v["taskId"] = json!(t.id);
            v["taskTitle"] = json!(t.title);
            v["teamId"] = json!(t.team_id);
            v
        })
        .collect::<Vec<_>>())
}

/// After a restart no role run survives: mark them as errors (the user repeats the role).
pub fn reconcile_runs(state: &mut State) {
    for team in &mut state.teams {
        for run in team
            .runs
            .iter_mut()
            .filter(|r| r.status == RoleRunStatus::Running)
        {
            run.status = RoleRunStatus::Error;
            run.notes = "Interrompida pelo reinício do app; repita o papel".into();
            run.finished_at = Some(now());
        }
    }
}

/// A new delivery was recorded: verdicts still running for the old SHA no longer apply.
pub fn supersede_runs(state: &mut State, task_id: &str) {
    for team in state.teams.iter_mut().filter(|t| t.task_id == task_id) {
        for run in team
            .runs
            .iter_mut()
            .filter(|r| r.status == RoleRunStatus::Running)
        {
            run.status = RoleRunStatus::Superseded;
            run.notes = "Nova entrega registrada durante a revisão".into();
            run.finished_at = Some(now());
        }
    }
}

fn latest_run<'a>(team: &'a Team, role_index: usize, sha: &str) -> Option<&'a RoleRun> {
    team.runs
        .iter()
        .rev()
        .find(|r| r.role_index == role_index && r.sha == sha)
}

/// The user's approval of a team task needs an `approve` verdict of every role on that SHA.
pub fn check_team_approved(state: &State, task: &Task, sha: &str) -> Result<(), String> {
    let Some(team_id) = &task.team_id else {
        return Ok(());
    };
    let team = state
        .teams
        .iter()
        .find(|t| &t.id == team_id)
        .ok_or("Equipe da tarefa não encontrada")?;
    for (i, role) in team.roles.iter().enumerate().skip(1) {
        let ok = latest_run(team, i, sha)
            .map(|r| r.status == RoleRunStatus::Approved)
            .unwrap_or(false);
        if !ok {
            return Err(format!(
                "{} ainda não aprovou o SHA {}; a aprovação final exige o parecer de todos os papéis",
                role.label,
                short(sha)
            ));
        }
    }
    Ok(())
}

fn team_status(team: &Team, task: &Task) -> &'static str {
    match task.stage {
        Stage::Queued => "queued",
        Stage::Running => "implementing",
        Stage::Verifying => "verifying",
        Stage::TeamReview => {
            if team.runs.iter().any(|r| r.status == RoleRunStatus::Running) {
                "reviewing"
            } else {
                "role_error"
            }
        }
        Stage::WaitingUser => "waiting_user",
        Stage::Fixing => "fixing",
        Stage::InReview => "awaiting_you",
        Stage::Ready => "approved",
        Stage::Integrated => "integrated",
        Stage::Blocked => "blocked",
        Stage::Uncertain => "uncertain",
        Stage::Discarded => "discarded",
        Stage::QuotaPaused => "quota_paused",
    }
}

/// Who holds the work right now (shown as "com: …").
fn holder(team: &Team, task: &Task) -> String {
    match task.stage {
        Stage::Queued | Stage::Running | Stage::Fixing | Stage::Uncertain => {
            team.roles[0].label.clone()
        }
        Stage::QuotaPaused => task
            .open_pause()
            .and_then(|p| team.roles.get(p.role_index))
            .map(|r| format!("{} (pausado por cota)", r.label))
            .unwrap_or_default(),
        Stage::Verifying => "Verificação".into(),
        Stage::TeamReview => team
            .runs
            .iter()
            .rev()
            .find(|r| r.status == RoleRunStatus::Running)
            .or(team.runs.last())
            .map(|r| r.label.clone())
            .unwrap_or_default(),
        Stage::WaitingUser | Stage::InReview | Stage::Ready => "Você".into(),
        _ => String::new(),
    }
}

/// Per-role state for the current delivered SHA.
fn pipeline(team: &Team, task: &Task) -> Value {
    let sha = task.current_delivery().map(|d| d.head_sha.clone());
    let roles: Vec<Value> = team
        .roles
        .iter()
        .enumerate()
        .map(|(i, role)| {
            let status = if i == 0 {
                match task.stage {
                    Stage::Queued => "pending",
                    Stage::Running | Stage::Fixing | Stage::Uncertain => "working",
                    Stage::QuotaPaused
                        if task.open_pause().map(|p| p.role_index) == Some(0) =>
                    {
                        "quota_paused"
                    }
                    Stage::WaitingUser
                        if task.open_question().map(|q| q.role_index) == Some(0) =>
                    {
                        "asked_user"
                    }
                    Stage::Blocked => "blocked",
                    _ if sha.is_some() => "delivered",
                    _ => "working",
                }
            } else {
                match sha.as_deref().and_then(|s| latest_run(team, i, s)) {
                    None => "pending",
                    Some(r) => match r.status {
                        RoleRunStatus::Running => "running",
                        RoleRunStatus::Approved => "approved",
                        RoleRunStatus::RequestedChanges => "requested_changes",
                        RoleRunStatus::AskedUser => "asked_user",
                        RoleRunStatus::Error => "error",
                        RoleRunStatus::Superseded => "pending",
                        RoleRunStatus::QuotaPaused => "quota_paused",
                    },
                }
            };
            json!({ "index": i, "role": role.role, "label": role.label, "executor": role.executor, "status": status })
        })
        .collect();
    json!(roles)
}

pub fn team_summary(team: &Team, tasks: &[Task]) -> Value {
    let mut v = json!(team);
    if let Some(task) = tasks.iter().find(|t| t.id == team.task_id) {
        v["status"] = json!(team_status(team, task));
        v["holder"] = json!(holder(team, task));
        v["pipeline"] = pipeline(team, task);
        v["stage"] = json!(task.stage);
        v["stageLabel"] = json!(task.stage.label());
        v["attempt"] = json!(task.attempt);
        v["headSha"] = json!(task.current_delivery().map(|d| d.head_sha.clone()));
    }
    v
}

/// Verdict from the role's `ORQ_VERDICT` file, or from the exit code when there is none.
fn verdict_from_file(path: &Path, exit_code: Option<i32>, log_tail: &str) -> Verdict {
    let parsed: Option<Value> = std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    if let Some(v) = parsed {
        let notes = v
            .get("notes")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        return match v.get("verdict").and_then(Value::as_str).unwrap_or("") {
            "approve" => Verdict::Approve(notes),
            "request_changes" => Verdict::Changes(if notes.is_empty() {
                "(sem observações)".into()
            } else {
                notes
            }),
            // Simulated reviewer whose account ran out: {"verdict": "quota_exhausted", ...}.
            "quota_exhausted" => Verdict::Quota(super::quota::hit_from(&v)),
            "ask_user" => match question_from(&v) {
                Some((q, o)) => Verdict::Ask(q, o),
                None => Verdict::Error("Pergunta sem texto no parecer".into()),
            },
            other => Verdict::Error(format!("Parecer desconhecido: {other:?}")),
        };
    }
    match exit_code {
        Some(0) => Verdict::Approve("Sem parecer escrito; comando terminou com código 0".into()),
        Some(code) => Verdict::Changes(format!("Comando terminou com código {code}: {log_tail}")),
        None => Verdict::Error("Comando não terminou".into()),
    }
}

/// `VEREDITO: APROVAR|AJUSTES` or `PERGUNTA: …` in what a native role said.
fn verdict_from_text(said: &str) -> Verdict {
    if let Some((q, o)) = native::parse_question(said) {
        return Verdict::Ask(q, o);
    }
    let line = said
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| l.to_uppercase().contains("VEREDITO:"));
    let notes = super::tail(said.trim(), 2_000);
    match line.map(str::to_uppercase) {
        Some(l) if l.contains("APROVAR") || l.contains("APROVADO") => Verdict::Approve(notes),
        Some(l) if l.contains("AJUSTE") => Verdict::Changes(notes),
        _ => Verdict::Error("O agente não deu um VEREDITO reconhecível".into()),
    }
}

pub(super) enum Verdict {
    Quota(native::QuotaHit),
    Approve(String),
    Changes(String),
    Ask(String, Vec<String>),
    Error(String),
}

fn role_prompt(team: &Team, role: &TeamRole, sha: &str, diff: &str, answers: &str) -> String {
    let duty = if role.role == "qa" {
        "Você é o QA desta equipe. Esta pasta é um checkout limpo do commit entregue. \
         Rode os testes e as verificações que fizerem sentido para o pedido e confira se o \
         comportamento pedido funciona. Não edite arquivos versionados."
    } else {
        "Você é o revisor de código desta equipe. Revise a mudança abaixo quanto a \
         correção, riscos e aderência ao pedido. Não edite arquivos."
    };
    let diff = if diff.len() > MAX_PROMPT_DIFF {
        format!(
            "{}\n… diff truncado",
            &diff[..floor_boundary(diff, MAX_PROMPT_DIFF)]
        )
    } else {
        diff.to_string()
    };
    let mut out = format!(
        "{duty}\n\nPedido: {}\n{}\n\nCommit entregue pelo implementador: {sha}\n\nDiff:\n{diff}\n\n\
         Termine com uma linha `VEREDITO: APROVAR` ou `VEREDITO: AJUSTES`, precedida das \
         observações para o implementador. Se precisar de uma decisão do usuário, termine com \
         `PERGUNTA: <pergunta>` e, se houver alternativas, `OPCOES: <a> | <b>`.",
        team.title, team.brief
    );
    if !answers.trim().is_empty() {
        out.push_str(&format!("\n\nRespostas do usuário:\n{}", answers.trim()));
    }
    out
}

impl Orchestrator {
    fn team_idx(state: &State, id: &str) -> Result<usize, String> {
        state
            .teams
            .iter()
            .position(|t| t.id == id)
            .ok_or_else(|| format!("Equipe não encontrada: {id}"))
    }

    /// Opens an ask_user card and pauses the task on it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn ask_user(
        state: &mut State,
        idx: usize,
        role_index: usize,
        sha: Option<String>,
        attempt: u32,
        question: String,
        options: Vec<String>,
        resume: Stage,
    ) {
        let asked_by = state.tasks[idx]
            .team_id
            .as_ref()
            .and_then(|id| state.teams.iter().find(|t| &t.id == id))
            .and_then(|t| t.roles.get(role_index))
            .map(|r| r.label.clone())
            .unwrap_or_else(|| "Implementador".into());
        let reason = format!("{asked_by} perguntou: {question}");
        state.tasks[idx].questions.push(Question {
            id: new_id("prg"),
            asked_by,
            role_index,
            sha,
            attempt,
            question,
            options,
            resume,
            asked_at: now(),
            answer: None,
            answered_by: None,
            answered_at: None,
        });
        Self::transition(state, idx, Stage::WaitingUser, &reason, "supervisor", None);
    }

    /// Creates the team and its shared task. Role 0 must be the implementer.
    pub(super) fn create_team(self: &Arc<Self>, p: &Value) -> Result<Value, String> {
        let project_id = req(p, "projectId")?.to_string();
        let title = req(p, "title")?.to_string();
        let brief = str_arg(p, "brief").unwrap_or("").to_string();
        let actor = str_arg(p, "actor").unwrap_or("operador").to_string();
        let auto_handoff = p
            .get("autoHandoff")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let raw = p
            .get("roles")
            .and_then(Value::as_array)
            .ok_or("Campo obrigatório ausente: roles")?;
        if !(MIN_ROLES..=MAX_ROLES).contains(&raw.len()) {
            return Err(format!(
                "Uma equipe precisa de {MIN_ROLES} a {MAX_ROLES} papéis (recebidos {})",
                raw.len()
            ));
        }
        let mut roles = vec![];
        let mut labels = BTreeSet::new();
        for (i, r) in raw.iter().enumerate() {
            let kind = str_arg(r, "role").unwrap_or(if i == 0 { "dev" } else { "reviewer" });
            if i == 0 && kind != "dev" {
                return Err("O primeiro papel da equipe é o implementador (dev)".into());
            }
            if i > 0 && !ROLE_KINDS.contains(&kind) {
                return Err(format!(
                    "Papel desconhecido: {kind} (use reviewer ou qa depois do implementador)"
                ));
            }
            let label = str_arg(r, "label")
                .unwrap_or(default_label(kind))
                .to_string();
            if !labels.insert(label.to_lowercase()) {
                return Err(format!("Nome de papel repetido: {label}"));
            }
            let command = str_arg(r, "executorCommand").unwrap_or("");
            let executor = if i == 0 && command.is_empty() {
                String::new() // project executor, resolved by insert_task
            } else {
                normalize_executor(command, i == 0).map_err(|e| format!("{label}: {e}"))?
            };
            roles.push((kind.to_string(), label, executor, command.to_string()));
        }
        let team = {
            let _ops = self.lock_ops();
            let mut state = self.lock_state();
            let id = new_id("eqp");
            let dev_cmd = roles[0].3.clone();
            let mut task = Self::insert_task(
                &mut state,
                &project_id,
                title.clone(),
                brief.clone(),
                &actor,
                None,
                Some(dev_cmd.as_str()),
            )?;
            let t = Self::task_idx(&state, &task.id)?;
            state.tasks[t].team_id = Some(id.clone());
            task.executor = state.tasks[t].executor.clone();
            let team = Team {
                id,
                project_id,
                title,
                brief,
                task_id: task.id.clone(),
                roles: roles
                    .into_iter()
                    .enumerate()
                    .map(|(i, (role, label, executor, _))| TeamRole {
                        role,
                        label,
                        executor: if i == 0 {
                            task.executor.clone()
                        } else {
                            executor
                        },
                    })
                    .collect(),
                runs: vec![],
                auto_handoff,
                created_by: actor.clone(),
                created_at: now(),
            };
            state.teams.push(team.clone());
            self.persist(&state)?;
            team
        };
        if p.get("start").and_then(Value::as_bool).unwrap_or(false) {
            self.start(&json!({"taskId": team.task_id, "actor": actor}))?;
        }
        self.get_team(&team.id)
    }

    pub(super) fn get_team(&self, id: &str) -> Result<Value, String> {
        let (team, tasks) = {
            let state = self.lock_state();
            (
                state.teams[Self::team_idx(&state, id)?].clone(),
                state.tasks.clone(),
            )
        };
        let mut v = team_summary(&team, &tasks);
        v["task"] = self.get_task(&team.task_id)?;
        v["runs"] = json!(team
            .runs
            .iter()
            .map(|r| {
                let mut rv = json!(r);
                rv["logTail"] = json!(tail(
                    &std::fs::read_to_string(&r.log_ref).unwrap_or_default(),
                    4_000
                ));
                rv
            })
            .collect::<Vec<_>>());
        Ok(v)
    }

    /// Starts role `role_index` on `sha`. Caller holds `ops`.
    pub(super) fn start_role_locked(self: &Arc<Self>, team_id: &str, role_index: usize, sha: &str) {
        let (team, run, project, task) = {
            let mut state = self.lock_state();
            let Ok(ti) = Self::team_idx(&state, team_id) else {
                return;
            };
            let team = state.teams[ti].clone();
            let Ok(idx) = Self::task_idx(&state, &team.task_id) else {
                return;
            };
            let task = state.tasks[idx].clone();
            let Ok(project) = Self::project_of(&state, &task) else {
                return;
            };
            let Some(role) = team.roles.get(role_index) else {
                return;
            };
            let run_id = new_id("pap");
            let log = self
                .evidence_dir(&task.id)
                .join("roles")
                .join(format!("{run_id}.log"));
            let run = RoleRun {
                id: run_id,
                role_index,
                label: role.label.clone(),
                sha: sha.to_string(),
                attempt: task.attempt,
                status: RoleRunStatus::Running,
                notes: String::new(),
                log_ref: log.to_string_lossy().into_owned(),
                started_at: now(),
                finished_at: None,
            };
            state.teams[ti].runs.push(run.clone());
            let reason = format!("SHA {} entregue a {}", short(sha), role.label);
            Self::transition(&mut state, idx, Stage::TeamReview, &reason, "equipe", None);
            let _ = self.persist(&state);
            (team, run, project, state.tasks[idx].clone())
        };
        let this = self.clone();
        std::thread::spawn(move || this.run_role(&team, &run, &project, &task));
    }

    /// Runs one role in its own clean, detached checkout of the SHA and records its verdict.
    fn run_role(self: &Arc<Self>, team: &Team, run: &RoleRun, project: &Project, task: &Task) {
        let role = &team.roles[run.role_index];
        let repo = PathBuf::from(&project.repo_root);
        let checkout = self
            .root
            .join("checkouts")
            .join(format!("{}-{}", task.id, run.id));
        let log = PathBuf::from(&run.log_ref);
        let evidence = self.evidence_dir(&task.id).join("roles").join(&run.id);
        let _ = std::fs::create_dir_all(&evidence);
        let diff_ref = task
            .current_delivery()
            .map(|d| d.diff_ref.clone())
            .unwrap_or_default();
        let answers = answers_text(task);
        let verdict = (|| -> Result<Verdict, String> {
            git::git(
                &repo,
                &[
                    "worktree",
                    "add",
                    "--detach",
                    &checkout.to_string_lossy(),
                    &run.sha,
                ],
            )?;
            if git::head(&checkout)? != run.sha || !git::status(&checkout, false)?.is_empty() {
                return Err("Checkout do papel não está limpo no SHA entregue".into());
            }
            let timeout = Duration::from_secs(project.executor_timeout_secs);
            let verdict = if let Some(spec) = role.executor.strip_prefix("native:") {
                let spec = native::parse(spec)?;
                let diff = std::fs::read_to_string(&diff_ref).unwrap_or_default();
                let resume = self.resume_for(task, run.attempt, run.role_index);
                match native::review(
                    &spec,
                    &checkout,
                    role_prompt(team, role, &run.sha, &diff, &answers),
                    &log,
                    timeout,
                    &resume,
                ) {
                    Ok(said) => verdict_from_text(&said),
                    Err(native::RunError::Quota(hit)) => return Ok(Verdict::Quota(hit)),
                    Err(native::RunError::Failed(e)) => return Err(e),
                }
            } else if let Some(command) = role.executor.strip_prefix("test:") {
                let verdict_file = evidence.join("verdict.json");
                let envs = [
                    ("ORQ_TASK_ID", task.id.clone()),
                    ("ORQ_ROLE", role.role.clone()),
                    ("ORQ_ROLE_LABEL", role.label.clone()),
                    ("ORQ_TESTED_SHA", run.sha.clone()),
                    ("ORQ_BRIEF", team.brief.clone()),
                    ("ORQ_DIFF_FILE", diff_ref.clone()),
                    ("ORQ_VERDICT", verdict_file.to_string_lossy().into_owned()),
                    ("ORQ_EVIDENCE_DIR", evidence.to_string_lossy().into_owned()),
                    ("ORQ_ANSWERS", answers.clone()),
                    (
                        "ORQ_RESUME_MODE",
                        super::quota::resume_mode(task, run.attempt, run.role_index),
                    ),
                ];
                let r = git::run_shell(command, &checkout, &envs, &log, timeout)?;
                if r.timed_out {
                    return Ok(Verdict::Error(format!(
                        "Excedeu {}s",
                        project.executor_timeout_secs
                    )));
                }
                let log_tail = tail(&std::fs::read_to_string(&log).unwrap_or_default(), 600);
                verdict_from_file(&verdict_file, r.exit_code, log_tail.trim())
            } else {
                return Err(format!("Executor inválido para {}", role.label));
            };
            // A reviewer never edits: a changed source makes its verdict untrustworthy.
            let modified = git::status(&checkout, true)?;
            if git::head(&checkout)? != run.sha || !modified.is_empty() {
                return Ok(Verdict::Error(format!(
                    "{} alterou fontes versionadas durante a revisão: {}",
                    role.label,
                    modified.trim()
                )));
            }
            Ok(verdict)
        })()
        .unwrap_or_else(Verdict::Error);
        let _ = git::git(
            &repo,
            &["worktree", "remove", "--force", &checkout.to_string_lossy()],
        );
        let _ = std::fs::remove_dir_all(&checkout);
        let _ = git::git(&repo, &["worktree", "prune"]);
        self.finish_role(&team.id, &run.id, verdict);
    }

    fn finish_role(self: &Arc<Self>, team_id: &str, run_id: &str, verdict: Verdict) {
        let _ops = self.lock_ops();
        let mut state = self.lock_state();
        let Ok(ti) = Self::team_idx(&state, team_id) else {
            return;
        };
        let Some(ri) = state.teams[ti].runs.iter().position(|r| r.id == run_id) else {
            return;
        };
        let run = state.teams[ti].runs[ri].clone();
        let task_id = state.teams[ti].task_id.clone();
        let Ok(idx) = Self::task_idx(&state, &task_id) else {
            return;
        };
        let current_sha = state.tasks[idx]
            .current_delivery()
            .map(|d| d.head_sha.clone());
        // Superseded (new delivery, restart) or the task moved on: the verdict no longer applies.
        if run.status != RoleRunStatus::Running
            || state.tasks[idx].stage != Stage::TeamReview
            || current_sha.as_deref() != Some(run.sha.as_str())
        {
            if state.teams[ti].runs[ri].status == RoleRunStatus::Running {
                state.teams[ti].runs[ri].status = RoleRunStatus::Superseded;
                state.teams[ti].runs[ri].finished_at = Some(now());
            }
            let _ = self.persist(&state);
            return;
        }
        if let Verdict::Quota(hit) = verdict {
            state.teams[ti].runs[ri].status = RoleRunStatus::QuotaPaused;
            state.teams[ti].runs[ri].notes = native::quota_reason(&hit);
            state.teams[ti].runs[ri].finished_at = Some(now());
            drop(state);
            self.on_quota_locked(&task_id, run.attempt, run.role_index, Some(run.sha), hit);
            return;
        }
        let (status, notes) = match &verdict {
            Verdict::Approve(n) => (RoleRunStatus::Approved, n.clone()),
            Verdict::Changes(n) => (RoleRunStatus::RequestedChanges, n.clone()),
            Verdict::Ask(q, _) => (RoleRunStatus::AskedUser, q.clone()),
            Verdict::Error(e) => (RoleRunStatus::Error, e.clone()),
            Verdict::Quota(_) => unreachable!("handled above"),
        };
        {
            let r = &mut state.teams[ti].runs[ri];
            r.status = status;
            r.notes = notes.clone();
            r.finished_at = Some(now());
        }
        let label = run.label.clone();
        let s = short(&run.sha).to_string();
        let total = state.teams[ti].roles.len();
        let auto = state.teams[ti].auto_handoff;
        let project = Self::project_of(&state, &state.tasks[idx]).ok();
        match verdict {
            Verdict::Approve(_) if run.role_index + 1 < total => {
                let _ = self.persist(&state);
                drop(state);
                self.start_role_locked(team_id, run.role_index + 1, &run.sha);
            }
            Verdict::Approve(_) => {
                let reason = format!(
                    "{label} aprovou o SHA {s}; toda a equipe aprovou, aguardando sua revisão"
                );
                Self::transition(&mut state, idx, Stage::InReview, &reason, "equipe", None);
                let _ = self.persist(&state);
            }
            Verdict::Changes(notes) => {
                let max = project.map(|p| p.max_attempts).unwrap_or(5);
                let to = if state.tasks[idx].attempt >= max {
                    Stage::Blocked
                } else {
                    Stage::Fixing
                };
                let reason = format!("{label} pediu ajustes no SHA {s}: {notes}");
                Self::transition(&mut state, idx, to, &reason, &label, None);
                let _ = self.persist(&state);
                drop(state);
                if auto && to == Stage::Fixing {
                    self.auto_handoff_locked(team_id, &task_id);
                }
            }
            Verdict::Ask(q, o) => {
                let attempt = state.tasks[idx].attempt;
                Self::ask_user(
                    &mut state,
                    idx,
                    run.role_index,
                    Some(run.sha.clone()),
                    attempt,
                    q,
                    o,
                    Stage::TeamReview,
                );
                let _ = self.persist(&state);
            }
            Verdict::Quota(_) => {}
            Verdict::Error(e) => {
                let reason = format!("{label} não deu parecer sobre o SHA {s}: {e}");
                Self::transition(
                    &mut state,
                    idx,
                    Stage::TeamReview,
                    &reason,
                    "supervisor",
                    None,
                );
                let _ = self.persist(&state);
            }
        }
    }

    /// Hands a task in correction back to the implementer (next attempt). Caller holds `ops`.
    pub(super) fn auto_handoff_locked(self: &Arc<Self>, team_id: &str, task_id: &str) {
        let auto = {
            let state = self.lock_state();
            Self::team_idx(&state, team_id)
                .map(|i| state.teams[i].auto_handoff)
                .unwrap_or(false)
        };
        if !auto {
            return;
        }
        let attempt = {
            let state = self.lock_state();
            match Self::task_idx(&state, task_id) {
                Ok(i) if state.tasks[i].stage == Stage::Fixing => state.tasks[i].attempt,
                _ => return,
            }
        };
        let _ = self.retry_locked(task_id, attempt, "equipe");
    }

    /// Repeats the first role that has not approved the current SHA (after an error/restart).
    pub(super) fn retry_role(self: &Arc<Self>, p: &Value) -> Result<Value, String> {
        let task_id = req(p, "taskId")?.to_string();
        let _ops = self.lock_ops();
        let (team_id, next, sha) = {
            let state = self.lock_state();
            let task = &state.tasks[Self::task_idx(&state, &task_id)?];
            let team_id = task
                .team_id
                .clone()
                .ok_or("Esta tarefa não é de uma equipe")?;
            if task.stage != Stage::TeamReview {
                return Err(format!(
                    "Repetir papel só vale na revisão da equipe (etapa {})",
                    task.stage.label()
                ));
            }
            let sha = task
                .current_delivery()
                .map(|d| d.head_sha.clone())
                .ok_or("Sem entrega")?;
            let team = &state.teams[Self::team_idx(&state, &team_id)?];
            if team.runs.iter().any(|r| r.status == RoleRunStatus::Running) {
                return Ok(json!({"duplicate": true}));
            }
            let next = (1..team.roles.len())
                .find(|i| {
                    latest_run(team, *i, &sha).map(|r| r.status) != Some(RoleRunStatus::Approved)
                })
                .ok_or("Todos os papéis já aprovaram este SHA")?;
            (team_id, next, sha)
        };
        self.start_role_locked(&team_id, next, &sha);
        drop(_ops);
        self.get_team(&team_id)
    }

    /// Answers an ask_user card and resumes whoever asked, on the same attempt / SHA.
    pub(super) fn answer_question(self: &Arc<Self>, p: &Value) -> Result<Value, String> {
        let task_id = req(p, "taskId")?.to_string();
        let question_id = req(p, "questionId")?.to_string();
        let answer = req(p, "answer")?.to_string();
        let actor = str_arg(p, "actor").unwrap_or("operador").to_string();
        let _ops = self.lock_ops();
        let (question, project, team_id) = {
            let mut state = self.lock_state();
            let idx = Self::task_idx(&state, &task_id)?;
            let task = &state.tasks[idx];
            let q = task
                .questions
                .iter()
                .find(|q| q.id == question_id)
                .cloned()
                .ok_or("Pergunta não encontrada")?;
            if let Some(prev) = &q.answer {
                return if *prev == answer {
                    Ok(json!({"duplicate": true, "task": task_view(task)}))
                } else {
                    Err(format!("Esta pergunta já foi respondida: {prev}"))
                };
            }
            if task.stage != Stage::WaitingUser {
                return Err(format!(
                    "A tarefa não espera resposta (etapa {})",
                    task.stage.label()
                ));
            }
            if q.resume == Stage::TeamReview
                && task.current_delivery().map(|d| d.head_sha.as_str()) != q.sha.as_deref()
            {
                return Err("A pergunta era sobre um SHA que não é mais a entrega atual".into());
            }
            let project = Self::project_of(&state, task)?;
            let team_id = task.team_id.clone();
            let qi = task
                .questions
                .iter()
                .position(|x| x.id == question_id)
                .unwrap_or_default();
            {
                let q = &mut state.tasks[idx].questions[qi];
                q.answer = Some(answer.clone());
                q.answered_by = Some(actor.clone());
                q.answered_at = Some(now());
            }
            let reason = format!("{actor} respondeu a {}: {answer}", q.asked_by);
            Self::transition(&mut state, idx, q.resume, &reason, &actor, None);
            self.persist(&state)?;
            (q, project, team_id)
        };
        match (question.resume, team_id) {
            (Stage::TeamReview, Some(team_id)) => {
                if let Some(sha) = &question.sha {
                    self.start_role_locked(&team_id, question.role_index, sha);
                }
            }
            _ => self.spawn_executor(&task_id, question.attempt, &project),
        }
        drop(_ops);
        let view = self.get_task(&task_id)?;
        Ok(json!({"duplicate": false, "task": view}))
    }
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn parses_native_verdicts_and_questions() {
        assert!(matches!(
            verdict_from_text("ok\nVEREDITO: APROVAR"),
            Verdict::Approve(_)
        ));
        assert!(matches!(
            verdict_from_text("falta teste\nVeredito: ajustes"),
            Verdict::Changes(_)
        ));
        match verdict_from_text("PERGUNTA: Qual banco?\nOPCOES: SQLite | Postgres") {
            Verdict::Ask(q, o) => {
                assert_eq!(q, "Qual banco?");
                assert_eq!(o, vec!["SQLite", "Postgres"]);
            }
            _ => panic!("esperava pergunta"),
        }
        assert!(matches!(verdict_from_text("sem nada"), Verdict::Error(_)));
    }

    #[test]
    fn multi_line_agent_messages_keep_their_verdict_and_question() {
        let out = "[status] Conta: A | modelo: sonnet\n[output] Tudo certo.\nPERGUNTA: Publicar?\nOPCOES: sim | nao\n[status] fim";
        let said = super::native::summary(out);
        assert_eq!(said, "Tudo certo.\nPERGUNTA: Publicar?\nOPCOES: sim | nao");
        assert!(matches!(verdict_from_text(&said), Verdict::Ask(_, _)));
        let out = "[output] Revisei o diff.\nVEREDITO: APROVAR";
        assert!(matches!(
            verdict_from_text(&super::native::summary(out)),
            Verdict::Approve(_)
        ));
    }

    #[test]
    fn question_from_handoff() {
        let (q, o) =
            question_from(&json!({"question": "Usar tema escuro?", "options": ["Sim", "Não"]}))
                .unwrap();
        assert_eq!(q, "Usar tema escuro?");
        assert_eq!(o.len(), 2);
        assert!(question_from(&json!({"summary": "x"})).is_none());
        assert!(question_from(&json!({"askUser": {"question": "  "}})).is_none());
    }
}
