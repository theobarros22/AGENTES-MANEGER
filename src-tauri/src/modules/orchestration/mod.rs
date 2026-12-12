//! P0 orchestration pilot: one project, one task, from the queue to review.
//!
//! Contract (docs/AGENTSROOM_ORCHESTRATION_PLAN.md §7–§9):
//! - A task runs in its own Git worktree and branch, created from a base SHA that is verified
//!   before the executor starts.
//! - A delivery is a commit. The supervisor verifies it in an exclusive, clean, detached checkout
//!   of that exact SHA and records the tested SHA with exit code, timeout, duration and log.
//!   Uncommitted changes in the implementer worktree never reach the verification.
//! - The implementer's claim never decides: a failed check sends the task back to correction.
//! - Review and integration decisions name a SHA. A different SHA needs a new check and a new
//!   decision. Repeating the same confirmation is idempotent and produces a single transition.
//!
//! Locking: `ops` serializes every mutation (commands and background completions) and may be
//! held across bounded Git I/O. `state` guards the in-memory records only; it is taken after
//! `ops`, never the other way round, and never held while running Git or user commands.
mod compare;
pub mod git;
pub mod model;
pub mod native;
mod notify;
mod quota;
mod split;
mod team;

pub use quota::{set_notice_hook, NoticeHook};

use model::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

const MAX_DIFF_BYTES: usize = 200_000;
const MAX_LOG_TAIL: usize = 12_000;

pub struct Orchestrator {
    root: PathBuf,
    ops: Mutex<()>,
    state: Mutex<State>,
}

static GLOBAL: Mutex<Option<Arc<Orchestrator>>> = Mutex::new(None);

/// `ABV_ORCHESTRATION_DIR` overrides the location (headless/CLI parity); default is
/// `<data dir>/orchestration`.
pub fn data_root() -> Result<PathBuf, String> {
    if let Some(dir) = std::env::var_os("ABV_ORCHESTRATION_DIR").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    Ok(crate::modules::account::get_data_dir()?.join("orchestration"))
}

pub fn global() -> Result<Arc<Orchestrator>, String> {
    let mut slot = GLOBAL.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(existing) = slot.as_ref() {
        return Ok(existing.clone());
    }
    let created = Orchestrator::open(data_root()?)?;
    *slot = Some(created.clone());
    quota::start_ticker(&created);
    Ok(created)
}

/// Shared entry point of the Tauri command and the admin HTTP route.
pub async fn execute(payload: Value) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || global()?.dispatch(payload))
        .await
        .map_err(|e| format!("Falha interna da orquestração: {e}"))?
}

#[tauri::command]
pub async fn orchestration_command(payload: Value) -> Result<Value, String> {
    execute(payload).await
}

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn short(sha: &str) -> &str {
    &sha[..sha.len().min(10)]
}

fn new_id(prefix: &str) -> String {
    format!(
        "{prefix}-{}",
        &uuid::Uuid::new_v4().simple().to_string()[..12]
    )
}

fn str_arg<'a>(payload: &'a Value, key: &str) -> Option<&'a str> {
    payload
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn req<'a>(payload: &'a Value, key: &str) -> Result<&'a str, String> {
    str_arg(payload, key).ok_or_else(|| format!("Campo obrigatório ausente: {key}"))
}

fn tail(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut start = text.len() - max;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    format!("…{}", &text[start..])
}

impl Orchestrator {
    pub fn open(root: PathBuf) -> Result<Arc<Self>, String> {
        for dir in ["worktrees", "checkouts", "evidence"] {
            std::fs::create_dir_all(root.join(dir)).map_err(|e| e.to_string())?;
        }
        let file = root.join("state.json");
        let mut state: State = match std::fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|e| format!("Estado da orquestração ilegível: {e}"))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => State {
                schema_version: SCHEMA_VERSION,
                next_seq: 1,
                ..Default::default()
            },
            Err(e) => return Err(e.to_string()),
        };
        Self::reconcile(&mut state);
        let this = Arc::new(Self {
            root,
            ops: Mutex::new(()),
            state: Mutex::new(state),
        });
        this.persist(&this.lock_state())?;
        Ok(this)
    }

    /// No executor or verification survives a restart: mark those links as uncertain instead
    /// of guessing (plan §8 "Reinício").
    fn reconcile(state: &mut State) {
        team::reconcile_runs(state);
        let ids: Vec<usize> = (0..state.tasks.len())
            .filter(|&i| {
                let t = &state.tasks[i];
                t.stage == Stage::Verifying
                    || (t.stage == Stage::Running && t.executor != "external")
            })
            .collect();
        for i in ids {
            if let Some(check) = state.tasks[i]
                .current_delivery_mut()
                .and_then(|d| d.check.as_mut())
                .filter(|c| c.status == CheckStatus::Running)
            {
                check.status = CheckStatus::Error;
                check.integrity = "interrompida pelo reinício".into();
                check.finished_at = Some(now());
            }
            Self::transition(
                state,
                i,
                Stage::Uncertain,
                "Processo interrompido pelo reinício; vínculo da execução incerto",
                "supervisor",
                None,
            );
        }
    }

    fn lock_state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn lock_ops(&self) -> MutexGuard<'_, ()> {
        self.ops.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Atomic write (temp file + rename). Small file; written under the state lock so that
    /// persisted order always matches in-memory order.
    fn persist(&self, state: &State) -> Result<(), String> {
        let tmp = self.root.join("state.json.tmp");
        let bytes = serde_json::to_vec_pretty(state).map_err(|e| e.to_string())?;
        std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, self.root.join("state.json")).map_err(|e| e.to_string())
    }

    fn transition(
        state: &mut State,
        idx: usize,
        to: Stage,
        reason: &str,
        actor: &str,
        key: Option<String>,
    ) {
        let seq = state.next_seq.max(1);
        state.next_seq = seq + 1;
        let task = &mut state.tasks[idx];
        let from = task.stage;
        task.stage = to;
        task.last_reason = reason.to_string();
        task.updated_at = now();
        task.waiting_reason = waiting_reason(task);
        let task_id = task.id.clone();
        state.events.push(Event {
            seq,
            task_id,
            from: Some(from),
            to,
            reason: reason.to_string(),
            actor: actor.to_string(),
            idempotency_key: key,
            at: now(),
        });
        // Só enfileira: a entrega acontece fora daqui, sem segurar o lock do estado.
        notify::on_transition(state, idx, from, to, reason);
    }

    fn task_idx(state: &State, id: &str) -> Result<usize, String> {
        state
            .tasks
            .iter()
            .position(|t| t.id == id)
            .ok_or_else(|| format!("Tarefa não encontrada: {id}"))
    }

    fn project_of(state: &State, task: &Task) -> Result<Project, String> {
        state
            .projects
            .iter()
            .find(|p| p.id == task.project_id)
            .cloned()
            .ok_or_else(|| "Projeto da tarefa não encontrado".to_string())
    }

    fn evidence_dir(&self, task_id: &str) -> PathBuf {
        self.root.join("evidence").join(task_id)
    }

    pub fn dispatch(self: &Arc<Self>, payload: Value) -> Result<Value, String> {
        let action = req(&payload, "action")?.to_string();
        match action.as_str() {
            "list" => self.list(),
            "get_task" => self.get_task(req(&payload, "taskId")?),
            "create_project" => self.create_project(&payload),
            "create_task" => self.create_task(&payload),
            "start" => self.start(&payload),
            "deliver" => self.deliver(&payload),
            "retry" => self.retry(&payload),
            "decide" => self.decide(&payload),
            "integrate" => self.integrate(&payload),
            "create_comparison" => self.create_comparison(&payload),
            "start_comparison" => self.start_comparison(&payload),
            "get_comparison" => self.get_comparison(req(&payload, "comparisonId")?),
            "pick_winner" => self.pick_winner(&payload),
            "create_team" => self.create_team(&payload),
            "get_team" => self.get_team(req(&payload, "teamId")?),
            "retry_role" => self.retry_role(&payload),
            "answer_question" => self.answer_question(&payload),
            "resume_quota" => self.resume_quota(&payload),
            "check_quota" => Ok(self.quota_tick()),
            "get_quota_policy" => self.get_quota_policy(),
            "set_quota_policy" => self.set_quota_policy(&payload),
            "create_split" => self.create_split(&payload),
            "get_split" => self.get_split(req(&payload, "splitId")?),
            "plan_split" => self.plan_split(&payload),
            "integrate_split" => self.integrate_split(&payload),
            other => Err(format!("Ação desconhecida: {other}")),
        }
    }

    // ----- queries -------------------------------------------------------------------------

    fn list(&self) -> Result<Value, String> {
        let (projects, tasks, comparisons, teams, splits) = {
            let state = self.lock_state();
            (
                state.projects.clone(),
                state.tasks.clone(),
                state.comparisons.clone(),
                state.teams.clone(),
                state.splits.clone(),
            )
        };
        let views: Vec<Value> = tasks.iter().map(task_view).collect();
        let comparisons: Vec<Value> = comparisons
            .iter()
            .map(|c| compare::comparison_summary(c, &tasks))
            .collect();
        let teams: Vec<Value> = teams
            .iter()
            .map(|t| team::team_summary(t, &tasks))
            .collect();
        Ok(json!({
            "projects": projects,
            "tasks": views,
            "comparisons": comparisons,
            "teams": teams,
            "questions": team::open_questions(&tasks),
            "quotaPaused": quota::open_pauses(&tasks),
            "notices": self.lock_state().notices.clone(),
            "splits": splits.iter().map(|s| split::split_view(s, &tasks)).collect::<Vec<_>>(),
        }))
    }

    fn get_task(&self, id: &str) -> Result<Value, String> {
        let (task, events) = {
            let state = self.lock_state();
            let idx = Self::task_idx(&state, id)?;
            let events: Vec<Event> = state
                .events
                .iter()
                .filter(|e| e.task_id == id)
                .cloned()
                .collect();
            (state.tasks[idx].clone(), events)
        };
        let mut view = task_view(&task);
        let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
        if let Some(delivery) = task.current_delivery() {
            let diff = read(&delivery.diff_ref);
            view["diff"] = json!(if diff.len() > MAX_DIFF_BYTES {
                format!(
                    "{}\n… diff truncado",
                    &diff[..floor_boundary(&diff, MAX_DIFF_BYTES)]
                )
            } else {
                diff
            });
            if let Some(check) = &delivery.check {
                view["checkLogTail"] = json!(tail(&read(&check.log_ref), MAX_LOG_TAIL));
            }
        }
        let exec_log = self
            .evidence_dir(&task.id)
            .join(format!("attempt-{}-executor.log", task.attempt));
        view["executorLogTail"] = json!(tail(
            &std::fs::read_to_string(exec_log).unwrap_or_default(),
            MAX_LOG_TAIL
        ));
        if let Some(wt) = &task.worktree {
            let path = Path::new(&wt.path);
            view["branchHead"] = json!(git::head(path).ok());
            view["worktreeDirty"] = json!(git::status(path, false)
                .map(|s| !s.is_empty())
                .unwrap_or(false));
        }
        view["events"] = json!(events);
        Ok(view)
    }

    // ----- commands ------------------------------------------------------------------------

    fn create_project(&self, p: &Value) -> Result<Value, String> {
        let name = req(p, "name")?.to_string();
        let repo = req(p, "repoPath")?;
        let verify = req(p, "verifyCommand")?.to_string();
        let top = git::git(Path::new(repo), &["rev-parse", "--show-toplevel"])
            .map_err(|_| format!("{repo} não é um repositório Git"))?;
        let canonical = dunce_canonical(Path::new(&top))?;
        let base_ref = str_arg(p, "baseRef").unwrap_or("HEAD").to_string();
        git::resolve_commit(&canonical, &base_ref)?;
        let num = |k: &str, d: u64| {
            p.get(k)
                .and_then(Value::as_u64)
                .filter(|v| *v > 0)
                .unwrap_or(d)
        };
        let project = Project {
            id: new_id("prj"),
            name,
            repo_root: canonical.to_string_lossy().into_owned(),
            base_ref,
            verify_command: verify,
            executor_command: str_arg(p, "executorCommand").unwrap_or("").to_string(),
            verify_timeout_secs: num("verifyTimeoutSecs", 600),
            executor_timeout_secs: num("executorTimeoutSecs", 1800),
            max_attempts: num("maxAttempts", 5) as u32,
            integration_policy: "decisão explícita por SHA".into(),
            created_at: now(),
        };
        let _ops = self.lock_ops();
        let mut state = self.lock_state();
        state.projects.push(project.clone());
        self.persist(&state)?;
        Ok(json!(project))
    }

    fn create_task(&self, p: &Value) -> Result<Value, String> {
        let project_id = req(p, "projectId")?;
        let title = req(p, "title")?.to_string();
        let actor = str_arg(p, "actor").unwrap_or("operador");
        let _ops = self.lock_ops();
        let mut state = self.lock_state();
        let task = Self::insert_task(
            &mut state,
            project_id,
            title,
            str_arg(p, "brief").unwrap_or("").to_string(),
            actor,
            None,
            Self::task_executor_override(p)?,
        )?;
        self.persist(&state)?;
        Ok(task_view(&task))
    }

    /// A task may pick a native agent (or the external executor) instead of the project's
    /// executor. Shell commands stay a project-level setting.
    fn task_executor_override(p: &Value) -> Result<Option<&str>, String> {
        match str_arg(p, "executorCommand") {
            None => Ok(None),
            Some(c) if c == "external" || c.starts_with("native:") => Ok(Some(c)),
            Some(_) => Err(
                "Por tarefa, o executor só pode ser native:<serviço>:<modelo> ou external".into(),
            ),
        }
    }

    /// Creates a queued task. `candidate` = (comparison id, label, executor command override).
    fn insert_task(
        state: &mut State,
        project_id: &str,
        title: String,
        brief: String,
        actor: &str,
        candidate: Option<(&str, &str, &str)>,
        executor_override: Option<&str>,
    ) -> Result<Task, String> {
        let project = state
            .projects
            .iter()
            .find(|x| x.id == project_id)
            .ok_or("Projeto não encontrado")?;
        let command = candidate
            .map(|(_, _, cmd)| cmd.trim())
            .filter(|c| !c.is_empty())
            .or(executor_override.map(str::trim).filter(|c| !c.is_empty()))
            .unwrap_or(project.executor_command.as_str());
        // A candidate may opt out of the project executor with the literal "external".
        let executor = if command.is_empty() || command == "external" {
            "external".to_string()
        } else if let Some(spec) = command.strip_prefix("native:") {
            let spec = native::parse(spec)?;
            format!("native:{}:{}", spec.provider, spec.model)
        } else {
            format!("test:{command}")
        };
        let mut task = Task {
            id: new_id("tsk"),
            project_id: project_id.to_string(),
            title,
            brief,
            stage: Stage::Queued,
            attempt: 0,
            executor,
            worktree: None,
            deliveries: vec![],
            decisions: vec![],
            waiting_reason: String::new(),
            last_reason: "Tarefa criada".into(),
            created_at: now(),
            updated_at: now(),
            comparison_id: candidate.map(|(c, _, _)| c.to_string()),
            candidate_label: candidate.map(|(_, l, _)| l.to_string()).unwrap_or_default(),
            team_id: None,
            questions: vec![],
            quota_pauses: vec![],
            split_id: None,
        };
        task.waiting_reason = waiting_reason(&task);
        let seq = state.next_seq.max(1);
        state.next_seq = seq + 1;
        state.events.push(Event {
            seq,
            task_id: task.id.clone(),
            from: None,
            to: Stage::Queued,
            reason: "Tarefa criada".into(),
            actor: actor.into(),
            idempotency_key: None,
            at: now(),
        });
        state.tasks.push(task.clone());
        Ok(task)
    }

    /// Fila → Em execução. Creates the worktree and branch from the verified base SHA.
    fn start(self: &Arc<Self>, p: &Value) -> Result<Value, String> {
        let id = req(p, "taskId")?;
        let actor = str_arg(p, "actor").unwrap_or("operador").to_string();
        let _ops = self.lock_ops();
        let (task, project) = {
            let state = self.lock_state();
            let idx = Self::task_idx(&state, id)?;
            let task = state.tasks[idx].clone();
            (task.clone(), Self::project_of(&state, &task)?)
        };
        if task.stage != Stage::Queued {
            // Repeated start (double click, retried request): single transition.
            return Ok(json!({ "duplicate": true, "task": task_view(&task) }));
        }
        let repo = PathBuf::from(&project.repo_root);
        let base_sha = git::resolve_commit(&repo, &project.base_ref)?;
        let branch = format!("orq/{}", task.id);
        let wt_path = self.root.join("worktrees").join(&task.id);
        // The task is still queued, so nothing recorded this worktree or branch: they are
        // leftovers of a start interrupted before it was persisted (crash, failed check).
        // Without this cleanup the task could never start again.
        discard_unrecorded_worktree(&repo, &wt_path, &branch);
        git::git(
            &repo,
            &[
                "worktree",
                "add",
                "-b",
                &branch,
                &wt_path.to_string_lossy(),
                &base_sha,
            ],
        )?;
        // Base SHA must be verified before launching anything in the worktree.
        let actual = match git::head(&wt_path) {
            Ok(sha) => sha,
            Err(e) => {
                discard_unrecorded_worktree(&repo, &wt_path, &branch);
                return Err(e);
            }
        };
        if actual != base_sha {
            discard_unrecorded_worktree(&repo, &wt_path, &branch);
            return Err(format!(
                "Worktree iniciou em {actual}, esperado SHA base {base_sha}"
            ));
        }
        let worktree = Worktree {
            path: wt_path.to_string_lossy().into_owned(),
            branch,
            base_sha: base_sha.clone(),
        };
        let view = {
            let mut state = self.lock_state();
            let idx = Self::task_idx(&state, id)?;
            state.tasks[idx].worktree = Some(worktree);
            state.tasks[idx].attempt = 1;
            Self::transition(
                &mut state,
                idx,
                Stage::Running,
                &format!(
                    "Supervisor assumiu a tentativa 1 sobre o SHA base {}",
                    short(&base_sha)
                ),
                &actor,
                None,
            );
            self.persist(&state)?;
            task_view(&state.tasks[idx])
        };
        self.spawn_executor(id, 1, &project);
        Ok(view)
    }

    /// Em correção / Vínculo a reconciliar → Em execução with a new identified attempt.
    fn retry(self: &Arc<Self>, p: &Value) -> Result<Value, String> {
        let id = req(p, "taskId")?;
        let seen = p
            .get("attempt")
            .and_then(Value::as_u64)
            .ok_or("Campo obrigatório ausente: attempt")? as u32;
        let actor = str_arg(p, "actor").unwrap_or("operador").to_string();
        let _ops = self.lock_ops();
        self.retry_locked(id, seen, &actor)
    }

    /// Body of `retry`; the caller holds `ops` (also used by the team hand-off).
    fn retry_locked(self: &Arc<Self>, id: &str, seen: u32, actor: &str) -> Result<Value, String> {
        let (view, attempt, project) = {
            let mut state = self.lock_state();
            let idx = Self::task_idx(&state, id)?;
            let task = &state.tasks[idx];
            if task.attempt != seen || !matches!(task.stage, Stage::Fixing | Stage::Uncertain) {
                // The confirmation refers to an attempt that was already retried.
                if task.attempt > seen {
                    return Ok(json!({ "duplicate": true, "task": task_view(task) }));
                }
                return Err(format!(
                    "Nova tentativa indisponível na etapa {}",
                    task.stage.label()
                ));
            }
            let project = Self::project_of(&state, task)?;
            let attempt = task.attempt + 1;
            state.tasks[idx].attempt = attempt;
            Self::transition(
                &mut state,
                idx,
                Stage::Running,
                &format!("Nova tentativa {attempt} identificada"),
                actor,
                None,
            );
            self.persist(&state)?;
            (task_view(&state.tasks[idx]), attempt, project)
        };
        self.spawn_executor(id, attempt, &project);
        Ok(view)
    }

    /// Runs the task's own executor (`test:<command>`); candidates of a comparison may each
    /// carry a different command. `external` waits for `deliver`.
    fn spawn_executor(self: &Arc<Self>, task_id: &str, attempt: u32, project: &Project) {
        let command = {
            let state = self.lock_state();
            let Ok(idx) = Self::task_idx(&state, task_id) else {
                return;
            };
            let executor = &state.tasks[idx].executor;
            if executor.starts_with("test:") || executor.starts_with("native:") {
                executor.clone()
            } else {
                return;
            }
        };
        let this = self.clone();
        let task_id = task_id.to_string();
        let project = project.clone();
        std::thread::spawn(move || this.run_executor(&task_id, attempt, &command, &project));
    }

    fn run_executor(
        self: &Arc<Self>,
        task_id: &str,
        attempt: u32,
        executor: &str,
        project: &Project,
    ) {
        let (worktree, brief, candidate, title, last_reason, answers, task) = {
            let state = self.lock_state();
            let Ok(idx) = Self::task_idx(&state, task_id) else {
                return;
            };
            let t = &state.tasks[idx];
            match &t.worktree {
                Some(w) => (
                    w.clone(),
                    t.brief.clone(),
                    t.candidate_label.clone(),
                    t.title.clone(),
                    // Why the previous attempt was not accepted (the retry itself overwrote
                    // last_reason): the latest move into correction.
                    state
                        .events
                        .iter()
                        .rev()
                        .find(|e| e.task_id == task_id && e.to == Stage::Fixing)
                        .map(|e| e.reason.clone())
                        .unwrap_or_default(),
                    team::answers_text(t),
                    t.clone(),
                ),
                None => return,
            }
        };
        if let Some(spec) = executor.strip_prefix("native:") {
            let evidence = self.evidence_dir(task_id);
            let _ = std::fs::create_dir_all(&evidence);
            let log = evidence.join(format!("attempt-{attempt}-executor.log"));
            let message = format!(
                "{title}\n\nTarefa {task_id}, tentativa {attempt}, agente {}",
                spec.replace(':', "/")
            );
            let resume = self.resume_for(&task, attempt, 0);
            let resumed = task.resumed_pause(attempt, 0).is_some();
            let run = native::parse(spec)
                .map_err(native::RunError::from)
                .and_then(|spec| {
                    native::run(
                        &spec,
                        Path::new(&worktree.path),
                        native::prompt(&title, &brief, attempt, &last_reason, &answers, resumed),
                        &message,
                        &log,
                        Duration::from_secs(project.executor_timeout_secs),
                        &resume,
                    )
                });
            let (outcome, handoff) = match run {
                Ok(o) => (Ok(()), o.handoff),
                Err(e) => (Err(e), Value::Null),
            };
            self.finish_executor(
                task_id,
                attempt,
                project,
                outcome,
                &handoff,
                "agente nativo",
            );
            return;
        }
        let Some(command) = executor.strip_prefix("test:") else {
            return;
        };
        let evidence = self.evidence_dir(task_id);
        let _ = std::fs::create_dir_all(&evidence);
        let handoff = evidence.join(format!("attempt-{attempt}-handoff.json"));
        let _ = std::fs::remove_file(&handoff);
        let log = evidence.join(format!("attempt-{attempt}-executor.log"));
        let envs = [
            ("ORQ_TASK_ID", task_id.to_string()),
            ("ORQ_ATTEMPT", attempt.to_string()),
            ("ORQ_BRIEF", brief),
            ("ORQ_BASE_SHA", worktree.base_sha.clone()),
            ("ORQ_HANDOFF", handoff.to_string_lossy().into_owned()),
            ("ORQ_CANDIDATE", candidate),
            (
                "ORQ_FEEDBACK",
                if attempt > 1 {
                    last_reason
                } else {
                    String::new()
                },
            ),
            ("ORQ_ANSWERS", answers),
            ("ORQ_RESUME_MODE", quota::resume_mode(&task, attempt, 0)),
        ];
        let run = git::run_shell(
            command,
            Path::new(&worktree.path),
            &envs,
            &log,
            Duration::from_secs(project.executor_timeout_secs),
        );
        let handoff: Value = std::fs::read(&handoff)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(Value::Null);
        // A simulated executor reports an exhausted account with {"quotaExhausted": true, ...}.
        let quota = handoff
            .get("quotaExhausted")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let outcome = match run {
            _ if quota => Err(native::RunError::Quota(quota::hit_from(&handoff))),
            Ok(r) if r.timed_out => Err(native::RunError::Failed(format!(
                "Executor excedeu {}s na tentativa {attempt}",
                project.executor_timeout_secs
            ))),
            Ok(r) if r.exit_code != Some(0) => Err(native::RunError::Failed(format!(
                "Executor terminou com código {:?} na tentativa {attempt}",
                r.exit_code
            ))),
            Ok(_) => Ok(()),
            Err(e) => Err(native::RunError::Failed(e)),
        };
        self.finish_executor(
            task_id,
            attempt,
            project,
            outcome,
            &handoff,
            "executor de teste",
        );
    }

    /// Common end of an executor run: record the delivery or move the task to fixing/blocked.
    fn finish_executor(
        self: &Arc<Self>,
        task_id: &str,
        attempt: u32,
        project: &Project,
        outcome: Result<(), native::RunError>,
        handoff: &Value,
        actor: &str,
    ) {
        let _ops = self.lock_ops();
        // A candidate discarded (or re-attempted) while its executor ran must not move again.
        {
            let state = self.lock_state();
            let current = Self::task_idx(&state, task_id)
                .map(|i| (state.tasks[i].stage, state.tasks[i].attempt))
                .ok();
            if current != Some((Stage::Running, attempt)) {
                return;
            }
        }
        if outcome.is_ok() {
            if let Some((question, options)) = team::question_from(handoff) {
                let mut state = self.lock_state();
                if let Ok(idx) = Self::task_idx(&state, task_id) {
                    Self::ask_user(
                        &mut state,
                        idx,
                        0,
                        None,
                        attempt,
                        question,
                        options,
                        Stage::Running,
                    );
                    let _ = self.persist(&state);
                }
                return;
            }
        }
        let outcome = match outcome {
            Err(native::RunError::Quota(hit)) => {
                // Stop where it was: no delivery, no attempt spent, resume point recorded.
                self.on_quota_locked(task_id, attempt, 0, None, hit);
                return;
            }
            Err(native::RunError::Failed(e)) => Err(e),
            Ok(()) => Ok(()),
        };
        let result =
            outcome.and_then(|_| self.record_delivery_locked(task_id, attempt, handoff, actor));
        if let Err(reason) = result {
            let mut state = self.lock_state();
            if let Ok(idx) = Self::task_idx(&state, task_id) {
                if state.tasks[idx].stage == Stage::Running && state.tasks[idx].attempt == attempt {
                    let to = if attempt >= project.max_attempts {
                        Stage::Blocked
                    } else {
                        Stage::Fixing
                    };
                    Self::transition(&mut state, idx, to, &reason, "supervisor", None);
                    let _ = self.persist(&state);
                }
            }
        }
    }

    /// Manual/external delivery of the current branch HEAD.
    fn deliver(self: &Arc<Self>, p: &Value) -> Result<Value, String> {
        let id = req(p, "taskId")?;
        let actor = str_arg(p, "actor")
            .unwrap_or("executor externo")
            .to_string();
        let _ops = self.lock_ops();
        let attempt = {
            let state = self.lock_state();
            let idx = Self::task_idx(&state, id)?;
            let t = &state.tasks[idx];
            let allowed = match t.stage {
                Stage::Running => t.executor == "external",
                Stage::Fixing
                | Stage::InReview
                | Stage::Ready
                | Stage::Uncertain
                | Stage::TeamReview => true,
                _ => false,
            };
            if !allowed {
                return Err(format!("Entrega indisponível na etapa {}", t.stage.label()));
            }
            t.attempt
        };
        let mut handoff = json!({});
        for key in ["summary", "claimedStatus", "pending"] {
            if let Some(v) = p.get(key) {
                handoff[key] = v.clone();
            }
        }
        self.record_delivery_locked(id, attempt, &handoff, &actor)?;
        let state = self.lock_state();
        let idx = Self::task_idx(&state, id)?;
        Ok(task_view(&state.tasks[idx]))
    }

    /// Records the branch HEAD as a delivery and starts the verification. Caller holds `ops`.
    fn record_delivery_locked(
        self: &Arc<Self>,
        task_id: &str,
        attempt: u32,
        handoff: &Value,
        actor: &str,
    ) -> Result<(), String> {
        let (worktree, project, previous) = {
            let state = self.lock_state();
            let idx = Self::task_idx(&state, task_id)?;
            let t = &state.tasks[idx];
            let w = t.worktree.clone().ok_or("Tarefa sem worktree")?;
            (
                w,
                Self::project_of(&state, t)?,
                t.current_delivery().cloned(),
            )
        };
        let wt = Path::new(&worktree.path);
        let head = git::head(wt)?;
        if head == worktree.base_sha {
            return Err("Nenhum commit novo sobre o SHA base; nada para entregar".into());
        }
        if let Some(prev) = previous.as_ref().filter(|d| d.head_sha == head) {
            return Err(format!(
                "O SHA {} já foi entregue e verificado; um novo commit é necessário",
                short(&prev.head_sha)
            ));
        }
        let repo = Path::new(&project.repo_root);
        let range = format!("{}..{}", worktree.base_sha, head);
        let changed: Vec<String> = git::git(repo, &["diff", "--name-only", &range])?
            .lines()
            .map(str::to_string)
            .collect();
        let diff_stat = git::git(repo, &["diff", "--stat", &range])?;
        let diff = git::git(repo, &["diff", &range])?;
        let delivery_id = new_id("ent");
        let evidence = self.evidence_dir(task_id);
        std::fs::create_dir_all(evidence.join("deliveries")).map_err(|e| e.to_string())?;
        let diff_ref = evidence
            .join("deliveries")
            .join(format!("{delivery_id}.diff"));
        std::fs::write(&diff_ref, &diff).map_err(|e| e.to_string())?;
        let mut pending: Vec<String> = handoff
            .get("pending")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        if !git::status(wt, false)?.is_empty() {
            pending.push(
                "A worktree do implementador tinha alterações não commitadas; elas não fazem parte desta entrega."
                    .into(),
            );
        }
        let delivery = Delivery {
            id: delivery_id,
            schema_version: SCHEMA_VERSION,
            attempt,
            step_id: "implementacao".into(),
            base_sha: worktree.base_sha.clone(),
            head_sha: head.clone(),
            summary: handoff
                .get("summary")
                .and_then(Value::as_str)
                .unwrap_or("(sem resumo do implementador)")
                .to_string(),
            claimed_status: handoff
                .get("claimedStatus")
                .and_then(Value::as_str)
                .map(String::from),
            changed_files: changed,
            diff_stat,
            diff_ref: diff_ref.to_string_lossy().into_owned(),
            pending,
            check: None,
            created_at: now(),
        };
        let delivery_id = delivery.id.clone();
        {
            let mut state = self.lock_state();
            let idx = Self::task_idx(&state, task_id)?;
            state.tasks[idx].deliveries.push(delivery);
            team::supersede_runs(&mut state, task_id);
            Self::transition(
                &mut state,
                idx,
                Stage::Verifying,
                &format!("Entrega do SHA {} registrada por {actor}", short(&head)),
                actor,
                None,
            );
            self.persist(&state)?;
        }
        let this = self.clone();
        let task_id = task_id.to_string();
        std::thread::spawn(move || this.run_verification(&task_id, &delivery_id, &head, &project));
        Ok(())
    }

    fn run_verification(
        self: &Arc<Self>,
        task_id: &str,
        delivery_id: &str,
        sha: &str,
        project: &Project,
    ) {
        let repo = PathBuf::from(&project.repo_root);
        let checkout = self
            .root
            .join("checkouts")
            .join(format!("{task_id}-{delivery_id}"));
        let evidence = self.evidence_dir(task_id).join("checks");
        let out_dir = evidence.join(delivery_id);
        let _ = std::fs::create_dir_all(&out_dir);
        let log = evidence.join(format!("{delivery_id}.log"));
        let started = now();
        {
            let _ops = self.lock_ops();
            let mut state = self.lock_state();
            if let Ok(idx) = Self::task_idx(&state, task_id) {
                if let Some(d) = state.tasks[idx]
                    .deliveries
                    .iter_mut()
                    .find(|d| d.id == delivery_id)
                {
                    d.check = Some(Check {
                        name: "verificacao-do-projeto".into(),
                        tested_sha: sha.to_string(),
                        status: CheckStatus::Running,
                        exit_code: None,
                        timed_out: false,
                        duration_ms: 0,
                        checkout_path: checkout.to_string_lossy().into_owned(),
                        integrity: "preparando checkout limpo".into(),
                        log_ref: log.to_string_lossy().into_owned(),
                        started_at: started,
                        finished_at: None,
                    });
                }
                let _ = self.persist(&state);
            }
        }
        let result = verify_in_clean_checkout(&repo, &checkout, sha, project, &out_dir, &log);
        // The exclusive checkout never outlives the check; evidence stays in the evidence dir.
        let _ = git::git(
            &repo,
            &["worktree", "remove", "--force", &checkout.to_string_lossy()],
        );
        let _ = std::fs::remove_dir_all(&checkout);
        let _ = git::git(&repo, &["worktree", "prune"]);
        let (status, exit_code, timed_out, duration_ms, integrity) = match result {
            Ok(v) => v,
            Err(e) => (CheckStatus::Error, None, false, 0, e),
        };
        let _ops = self.lock_ops();
        let mut state = self.lock_state();
        let Ok(idx) = Self::task_idx(&state, task_id) else {
            return;
        };
        let is_current =
            state.tasks[idx].current_delivery().map(|d| d.id.as_str()) == Some(delivery_id);
        let attempt = state.tasks[idx].attempt;
        if let Some(d) = state.tasks[idx]
            .deliveries
            .iter_mut()
            .find(|d| d.id == delivery_id)
        {
            if let Some(c) = d.check.as_mut() {
                c.status = status;
                c.exit_code = exit_code;
                c.timed_out = timed_out;
                c.duration_ms = duration_ms;
                c.integrity = integrity.clone();
                c.finished_at = Some(now());
            }
        }
        if is_current && state.tasks[idx].stage == Stage::Verifying {
            let s = short(sha);
            let (to, reason) = match status {
                CheckStatus::Passed => (
                    Stage::InReview,
                    format!("Verificação passou no SHA {s} (código 0, {duration_ms} ms)"),
                ),
                CheckStatus::Timeout => (
                    Stage::Fixing,
                    format!("Verificação excedeu o tempo no SHA {s}; volta para correção"),
                ),
                CheckStatus::Failed => (
                    Stage::Fixing,
                    format!(
                        "Teste falhou no SHA {s} (código {}); volta para correção",
                        exit_code.map(|c| c.to_string()).unwrap_or("?".into())
                    ),
                ),
                _ => (
                    Stage::Fixing,
                    format!("Verificação inválida no SHA {s}: {integrity}"),
                ),
            };
            let to = if to == Stage::Fixing && attempt >= project.max_attempts {
                Stage::Blocked
            } else {
                to
            };
            let team = state.tasks[idx].team_id.clone();
            match (to, team) {
                // A team task hands the verified SHA to its reviewer roles before the user.
                (Stage::InReview, Some(team_id)) => {
                    let reason = format!("{reason}; entregue à equipe para revisão");
                    Self::transition(
                        &mut state,
                        idx,
                        Stage::TeamReview,
                        &reason,
                        "supervisor",
                        None,
                    );
                    let _ = self.persist(&state);
                    drop(state);
                    self.start_role_locked(&team_id, 1, sha);
                    return;
                }
                (Stage::Fixing, Some(team_id)) => {
                    Self::transition(&mut state, idx, to, &reason, "supervisor", None);
                    let _ = self.persist(&state);
                    drop(state);
                    self.auto_handoff_locked(&team_id, task_id);
                    return;
                }
                _ => Self::transition(&mut state, idx, to, &reason, "supervisor", None),
            }
            // A verified part may complete its split: merge the parts in the background.
            if let (Stage::InReview, Some(split_id)) = (to, state.tasks[idx].split_id.clone()) {
                let _ = self.persist(&state);
                drop(state);
                let this = self.clone();
                std::thread::spawn(move || this.auto_integrate_split(&split_id));
                return;
            }
        }
        let _ = self.persist(&state);
    }

    fn idempotent_replay(&self, key: &str) -> Option<Value> {
        let state = self.lock_state();
        state.idempotency.get(key).map(|v| {
            let mut v = v.clone();
            v["duplicate"] = json!(true);
            v
        })
    }

    /// Review decision bound to a SHA: approve → Pronta para integrar, request_changes → correção.
    fn decide(&self, p: &Value) -> Result<Value, String> {
        let id = req(p, "taskId")?;
        let sha = req(p, "sha")?.to_string();
        let actor = req(p, "actor")?.to_string();
        let choice = match req(p, "choice")? {
            "approve" => Choice::Approve,
            "request_changes" => Choice::RequestChanges,
            other => return Err(format!("Escolha inválida: {other}")),
        };
        let choice_key = if choice == Choice::Approve {
            "approve"
        } else {
            "request_changes"
        };
        let key = str_arg(p, "idempotencyKey")
            .map(String::from)
            .unwrap_or_else(|| format!("decide:{id}:{sha}:{choice_key}"));
        let _ops = self.lock_ops();
        if let Some(replay) = self.idempotent_replay(&key) {
            return Ok(replay);
        }
        let (task, branch_head) = self.task_with_head(id)?;
        if task.stage != Stage::InReview {
            return Err(format!(
                "A tarefa não está em revisão (etapa {})",
                task.stage.label()
            ));
        }
        let delivery = task.current_delivery().ok_or("Sem entrega para revisar")?;
        if delivery.head_sha != sha {
            return Err(format!(
                "A revisão atual é do SHA {}; a decisão para {} não se aplica",
                short(&delivery.head_sha),
                short(&sha)
            ));
        }
        let check = delivery.check.as_ref().ok_or("Entrega sem verificação")?;
        if choice == Choice::Approve && task.comparison_id.is_some() {
            return Err(
                "Esta tarefa é candidata de uma comparação; aprove escolhendo o vencedor".into(),
            );
        }
        if choice == Choice::Approve
            && (check.status != CheckStatus::Passed || check.tested_sha != sha)
        {
            return Err("A aprovação exige verificação aprovada do mesmo SHA".into());
        }
        if choice == Choice::Approve {
            team::check_team_approved(&self.lock_state(), &task, &sha)?;
        }
        if branch_head.as_deref() != Some(sha.as_str()) {
            return Err(format!(
                "O branch avançou para {}; registre uma nova entrega para testar e revisar esse commit",
                branch_head.as_deref().map(short).unwrap_or("?")
            ));
        }
        let decision = Decision {
            id: new_id("dec"),
            delivery_id: delivery.id.clone(),
            sha: sha.clone(),
            actor: actor.clone(),
            choice,
            note: str_arg(p, "note").unwrap_or("").to_string(),
            idempotency_key: key.clone(),
            at: now(),
        };
        let (to, reason) = if choice == Choice::Approve {
            (
                Stage::Ready,
                format!("{actor} aprovou o SHA {}", short(&sha)),
            )
        } else {
            (
                Stage::Fixing,
                format!("{actor} pediu ajustes no SHA {}", short(&sha)),
            )
        };
        self.commit_decision(id, decision, to, &reason, &actor, key)
    }

    /// Integrator confirmation for the approved SHA. Records the decision; the actual merge
    /// into the base branch stays with the integrator (outside the pilot).
    fn integrate(&self, p: &Value) -> Result<Value, String> {
        let id = req(p, "taskId")?;
        let sha = req(p, "sha")?.to_string();
        let actor = req(p, "actor")?.to_string();
        let key = str_arg(p, "idempotencyKey")
            .map(String::from)
            .unwrap_or_else(|| format!("integrate:{id}:{sha}"));
        let _ops = self.lock_ops();
        if let Some(replay) = self.idempotent_replay(&key) {
            return Ok(replay);
        }
        let (task, branch_head) = self.task_with_head(id)?;
        if task.stage != Stage::Ready {
            return Err(format!(
                "Integração exige uma aprovação válida (etapa atual: {})",
                task.stage.label()
            ));
        }
        let delivery = task.current_delivery().ok_or("Sem entrega")?;
        let approved = approved_sha(&task);
        if approved.as_deref() != Some(sha.as_str()) {
            return Err(format!("O SHA {} não é o SHA aprovado", short(&sha)));
        }
        if branch_head.as_deref() != Some(sha.as_str()) {
            return Err(format!(
                "O branch mudou para {} depois da aprovação de {}; o novo commit exige nova entrega, novo teste e nova decisão",
                branch_head.as_deref().map(short).unwrap_or("?"),
                short(&sha)
            ));
        }
        let decision = Decision {
            id: new_id("dec"),
            delivery_id: delivery.id.clone(),
            sha: sha.clone(),
            actor: actor.clone(),
            choice: Choice::Integrate,
            note: str_arg(p, "note").unwrap_or("").to_string(),
            idempotency_key: key.clone(),
            at: now(),
        };
        let reason = format!("{actor} confirmou a integração do SHA {}", short(&sha));
        self.commit_decision(id, decision, Stage::Integrated, &reason, &actor, key)
    }

    fn task_with_head(&self, id: &str) -> Result<(Task, Option<String>), String> {
        let task = {
            let state = self.lock_state();
            state.tasks[Self::task_idx(&state, id)?].clone()
        };
        let head = task
            .worktree
            .as_ref()
            .and_then(|w| git::head(Path::new(&w.path)).ok());
        Ok((task, head))
    }

    fn commit_decision(
        &self,
        id: &str,
        decision: Decision,
        to: Stage,
        reason: &str,
        actor: &str,
        key: String,
    ) -> Result<Value, String> {
        let mut state = self.lock_state();
        let idx = Self::task_idx(&state, id)?;
        state.tasks[idx].decisions.push(decision.clone());
        Self::transition(&mut state, idx, to, reason, actor, Some(key.clone()));
        let response = json!({
            "duplicate": false,
            "decision": decision,
            "task": task_view(&state.tasks[idx]),
        });
        state.idempotency.insert(key, response.clone());
        self.persist(&state)?;
        Ok(response)
    }
}

type CheckOutcome = (CheckStatus, Option<i32>, bool, u64, String);

/// Creates an exclusive detached checkout of `sha`, proves it is clean and at `sha`, runs the
/// project's verification with outputs in the evidence dir, and proves the versioned sources
/// did not change during the run.
fn verify_in_clean_checkout(
    repo: &Path,
    checkout: &Path,
    sha: &str,
    project: &Project,
    out_dir: &Path,
    log: &Path,
) -> Result<CheckOutcome, String> {
    if checkout.exists() {
        let _ = git::git(
            repo,
            &["worktree", "remove", "--force", &checkout.to_string_lossy()],
        );
        let _ = std::fs::remove_dir_all(checkout);
        let _ = git::git(repo, &["worktree", "prune"]);
    }
    git::git(
        repo,
        &[
            "worktree",
            "add",
            "--detach",
            &checkout.to_string_lossy(),
            sha,
        ],
    )?;
    let at = git::head(checkout)?;
    if at != sha {
        return Err(format!("Checkout em {at}, esperado {sha}"));
    }
    if !git::status(checkout, false)?.is_empty() {
        return Err("Checkout de verificação não está limpo".into());
    }
    let envs = [
        ("ORQ_TESTED_SHA", sha.to_string()),
        ("ORQ_EVIDENCE_DIR", out_dir.to_string_lossy().into_owned()),
    ];
    let run = git::run_shell(
        &project.verify_command,
        checkout,
        &envs,
        log,
        Duration::from_secs(project.verify_timeout_secs),
    )?;
    // Integrity after the run: same commit and no versioned source modified.
    let after = git::head(checkout)?;
    let modified = git::status(checkout, true)?;
    if after != sha || !modified.is_empty() {
        return Ok((
            CheckStatus::Error,
            run.exit_code,
            run.timed_out,
            run.duration_ms,
            format!(
                "fontes versionadas alteradas durante a verificação: {}",
                modified.trim()
            ),
        ));
    }
    let status = if run.timed_out {
        CheckStatus::Timeout
    } else if run.exit_code == Some(0) {
        CheckStatus::Passed
    } else {
        CheckStatus::Failed
    };
    Ok((
        status,
        run.exit_code,
        run.timed_out,
        run.duration_ms,
        "checkout limpo e exclusivo; fontes inalteradas".into(),
    ))
}

/// Removes a task worktree and its `orq/<task>` branch that no record points to.
fn discard_unrecorded_worktree(repo: &Path, wt_path: &Path, branch: &str) {
    if wt_path.exists() {
        let _ = git::git(
            repo,
            &["worktree", "remove", "--force", &wt_path.to_string_lossy()],
        );
        let _ = std::fs::remove_dir_all(wt_path);
    }
    let _ = git::git(repo, &["worktree", "prune"]);
    if git::git(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ],
    )
    .is_ok()
    {
        let _ = git::git(repo, &["branch", "-D", branch]);
    }
}

fn floor_boundary(text: &str, mut at: usize) -> usize {
    while at > 0 && !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn dunce_canonical(path: &Path) -> Result<PathBuf, String> {
    let c = std::fs::canonicalize(path).map_err(|e| e.to_string())?;
    // Strip the Windows verbatim prefix so Git accepts the path.
    #[cfg(windows)]
    {
        let s = c.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            if !rest.starts_with("UNC\\") {
                return Ok(PathBuf::from(rest));
            }
        }
    }
    Ok(c)
}

fn approved_sha(task: &Task) -> Option<String> {
    let current = task.current_delivery()?;
    task.decisions
        .iter()
        .rev()
        .find(|d| d.delivery_id == current.id && d.choice == Choice::Approve)
        .map(|d| d.sha.clone())
}

fn waiting_reason(task: &Task) -> String {
    let sha = task
        .current_delivery()
        .map(|d| short(&d.head_sha).to_string())
        .unwrap_or_default();
    match task.stage {
        Stage::Queued => "Aguardando o operador iniciar".into(),
        Stage::Running if task.executor == "external" => {
            "Aguardando a entrega do executor externo".into()
        }
        Stage::Running if task.executor.starts_with("native:") => format!(
            "Agente {} trabalhando na tentativa {}",
            task.executor["native:".len()..].replace(':', "/"),
            task.attempt
        ),
        Stage::Running => format!("Executor trabalhando na tentativa {}", task.attempt),
        Stage::Verifying => format!("Executando testes do SHA {sha} em checkout limpo"),
        Stage::InReview => format!("Aguardando revisão do SHA {sha}"),
        Stage::Fixing => format!("Aguardando correção: {}", task.last_reason),
        Stage::Ready => format!("Aguardando o integrador confirmar o SHA {sha}"),
        Stage::Integrated => String::new(),
        Stage::Uncertain => {
            "Vínculo incerto após reinício: autorize nova tentativa ou registre a entrega".into()
        }
        Stage::Blocked => format!("Bloqueada: {}", task.last_reason),
        Stage::Discarded => task.last_reason.clone(),
        Stage::TeamReview => format!("Equipe revisando o SHA {sha}"),
        Stage::WaitingUser => match task.open_question() {
            Some(q) => format!("{} pergunta: {}", q.asked_by, q.question),
            None => "Aguardando sua resposta".into(),
        },
        Stage::QuotaPaused => match task.open_pause() {
            Some(p) => p.message.clone(),
            None => "Pausada por cota".into(),
        },
    }
}

fn next_actions(task: &Task) -> Vec<Value> {
    let sha = task.current_delivery().map(|d| d.head_sha.clone());
    let passed = task
        .current_delivery()
        .and_then(|d| d.check.as_ref())
        .map(|c| c.status == CheckStatus::Passed && Some(&c.tested_sha) == sha.as_ref())
        .unwrap_or(false);
    let external = task.executor == "external";
    let mut out = vec![];
    match task.stage {
        Stage::Queued => out.push(json!({"action": "start", "label": "Iniciar execução"})),
        Stage::Running if external => {
            out.push(json!({"action": "deliver", "label": "Registrar entrega"}))
        }
        Stage::InReview => {
            match (&task.comparison_id, passed) {
                (Some(cmp), true) => out.push(json!({"action": "pick_winner", "comparisonId": cmp, "sha": sha, "label": "Escolher como vencedor"})),
                (None, true) => out.push(json!({"action": "decide", "choice": "approve", "sha": sha, "label": "Aprovar SHA"})),
                _ => {}
            }
            out.push(json!({"action": "decide", "choice": "request_changes", "sha": sha, "label": "Pedir ajustes"}));
            out.push(json!({"action": "deliver", "label": "Registrar nova entrega"}));
        }
        Stage::Fixing | Stage::Uncertain => {
            out.push(
                json!({"action": "retry", "attempt": task.attempt, "label": "Nova tentativa"}),
            );
            out.push(json!({"action": "deliver", "label": "Registrar entrega"}));
        }
        Stage::WaitingUser => {
            if let Some(q) = task.open_question() {
                out.push(
                    json!({"action": "answer_question", "questionId": q.id, "label": "Responder"}),
                );
            }
        }
        Stage::TeamReview => {
            out.push(json!({"action": "retry_role", "label": "Repetir papel"}));
            out.push(json!({"action": "deliver", "label": "Registrar nova entrega"}));
        }
        Stage::QuotaPaused => out.push(json!({"action": "resume_quota", "label": "Retomar agora"})),
        Stage::Ready => {
            out.push(json!({"action": "integrate", "sha": approved_sha(task), "label": "Confirmar integração"}));
            out.push(json!({"action": "deliver", "label": "Registrar nova entrega"}));
        }
        _ => {}
    }
    out
}

pub fn task_view(task: &Task) -> Value {
    let mut v = json!(task);
    v["stageLabel"] = json!(task.stage.label());
    v["nextActions"] = json!(next_actions(task));
    v["approvedSha"] = json!(approved_sha(task));
    v["currentDelivery"] = json!(task.current_delivery());
    v
}

#[cfg(all(test, not(windows)))]
mod tests;
