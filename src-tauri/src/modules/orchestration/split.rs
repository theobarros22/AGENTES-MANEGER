//! "Dividir": one request split into parts that different agents do at the same time.
//!
//! 1. A planner (native agent, test command or the user) splits the request into 2–6 parts.
//!    A native planner reads a clean, detached checkout of the base SHA and never edits.
//! 2. Each part becomes an ordinary task with its own worktree, delivery and verification in a
//!    clean checkout of the delivered SHA. Native agents still run one at a time (see
//!    `native::run_job`).
//! 3. When every part is verified, the delivered SHAs are merged in part order into a new
//!    integration task (`orq/<task>` from the same base). A conflict stops the integration and
//!    names the part and the files. A clean merge is delivered and verified again, so the
//!    project check runs on the combined code, and the user approves that tested SHA.
use super::*;

pub const MIN_PARTS: usize = 2;
pub const MAX_PARTS: usize = 6;
const MAX_WORKERS: usize = 4;

/// Stages where a part's delivery is verified and waiting for the user.
fn part_done(stage: Stage) -> bool {
    matches!(stage, Stage::InReview | Stage::Ready)
}

fn normalize_executor(command: &str) -> Result<String, String> {
    let command = command.trim();
    if command.is_empty() {
        return Err("Informe o agente de cada parte".into());
    }
    if let Some(spec) = command.strip_prefix("native:") {
        let spec = native::parse(spec)?;
        return Ok(format!("native:{}:{}", spec.provider, spec.model));
    }
    Ok(format!("test:{command}"))
}

/// Parts written by a native planner:
///
/// ```text
/// PARTE: Título curto
/// O que fazer e quais arquivos.
/// ```
pub fn parse_parts(said: &str) -> Vec<(String, String)> {
    let mut parts: Vec<(String, String)> = vec![];
    for line in said.lines() {
        let clean = line.trim().trim_start_matches(['*', '#', '-', ' ']);
        let upper = clean.to_uppercase();
        let header = upper.starts_with("PARTE")
            && clean
                .find(':')
                .is_some_and(|i| i <= 10 && clean[5..i].trim().chars().all(|c| c.is_ascii_digit()));
        if header {
            let title = clean.split_once(':').map(|x| x.1).unwrap_or("").trim();
            let title = title.trim_matches('*').trim();
            if !title.is_empty() {
                parts.push((title.to_string(), String::new()));
            }
        } else if let Some(last) = parts.last_mut() {
            if !clean.is_empty() || !last.1.is_empty() {
                if !last.1.is_empty() {
                    last.1.push('\n');
                }
                last.1.push_str(line.trim_end());
            }
        }
    }
    for p in parts.iter_mut() {
        p.1 = p.1.trim().to_string();
    }
    parts
}

fn parts_from_json(v: &Value) -> Vec<(String, String)> {
    v.get("parts")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|p| {
                    let title = p.get("title")?.as_str()?.trim().to_string();
                    let brief = p.get("brief").and_then(Value::as_str).unwrap_or("");
                    (!title.is_empty()).then(|| (title, brief.trim().to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn plan_prompt(split: &Split) -> String {
    format!(
        "Você é o planejador de uma equipe de agentes. Esta pasta é um checkout limpo do projeto; \
         leia o que precisar, mas NÃO edite nada.\n\n\
         Pedido:\n{brief}\n\n\
         Divida o pedido em {min} a {max} partes que agentes diferentes possam fazer ao mesmo \
         tempo, cada um na sua cópia do projeto. As partes serão juntadas depois com git merge, \
         então cada parte deve mexer em arquivos diferentes sempre que possível. Diga em cada \
         parte quais arquivos ela cria ou altera.\n\n\
         Responda só com as partes, neste formato:\n\
         PARTE: título curto\n\
         descrição do que fazer, arquivos envolvidos e como testar\n",
        brief = if split.brief.trim().is_empty() {
            &split.title
        } else {
            &split.brief
        },
        min = MIN_PARTS,
        max = split.max_parts,
    )
}

fn part_brief(split: &Split, index: usize, part: &SplitPart) -> String {
    let others: Vec<String> = split
        .parts
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != index)
        .map(|(i, p)| format!("- Parte {}: {}", i + 1, p.title))
        .collect();
    format!(
        "Pedido geral: {general}\n\n\
         Sua parte ({n} de {total}): {title}\n{brief}\n\n\
         Faça só esta parte. Outros agentes fazem, ao mesmo tempo, as outras partes:\n{others}\n\
         Evite mexer nos arquivos delas; as partes serão juntadas com git merge.",
        general = if split.brief.trim().is_empty() {
            &split.title
        } else {
            &split.brief
        },
        n = index + 1,
        total = split.parts.len(),
        title = part.title,
        brief = part.brief,
        others = others.join("\n"),
    )
}

/// Status shown for the whole split.
fn split_status(split: &Split, tasks: &[Task]) -> &'static str {
    match split.plan_status.as_str() {
        "planning" => return "planning",
        "error" => return "plan_error",
        _ => {}
    }
    let find = |id: &Option<String>| {
        id.as_ref()
            .and_then(|id| tasks.iter().find(|t| &t.id == id))
    };
    if let Some(int) = split
        .integration_task_ids
        .last()
        .and_then(|id| tasks.iter().find(|t| &t.id == id))
        .filter(|t| t.stage != Stage::Discarded)
    {
        return match int.stage {
            Stage::Queued | Stage::Running | Stage::QuotaPaused => "merging",
            Stage::Verifying => "verifying",
            Stage::InReview => "in_review",
            Stage::Ready => "approved",
            Stage::Integrated => "integrated",
            _ if !split.merge_note.is_empty() => "conflict",
            _ => "integration_failed",
        };
    }
    let all_done = split
        .parts
        .iter()
        .all(|p| find(&p.task_id).is_some_and(|t| part_done(t.stage)));
    if all_done {
        "ready_to_merge"
    } else {
        "working"
    }
}

pub fn split_view(split: &Split, tasks: &[Task]) -> Value {
    let find = |id: &str| tasks.iter().find(|t| t.id == id);
    let parts: Vec<Value> = split
        .parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let t = p.task_id.as_deref().and_then(find);
            json!({
                "index": i + 1,
                "title": p.title,
                "brief": p.brief,
                "executor": p.executor,
                "taskId": p.task_id,
                "stage": t.map(|t| t.stage),
                "stageLabel": t.map(|t| t.stage.label()),
                "sha": t.and_then(|t| t.current_delivery()).map(|d| d.head_sha.clone()),
                "done": t.is_some_and(|t| part_done(t.stage)),
            })
        })
        .collect();
    let integration = split
        .integration_task_ids
        .last()
        .and_then(|id| find(id))
        .map(|t| {
            json!({
                "taskId": t.id,
                "stage": t.stage,
                "stageLabel": t.stage.label(),
                "sha": t.current_delivery().map(|d| d.head_sha.clone()),
                "reason": t.last_reason,
            })
        });
    let mut v = json!(split);
    v["parts"] = json!(parts);
    v["integration"] = json!(integration);
    v["status"] = json!(split_status(split, tasks));
    v
}

impl Orchestrator {
    fn split_idx(state: &State, id: &str) -> Result<usize, String> {
        state
            .splits
            .iter()
            .position(|s| s.id == id)
            .ok_or_else(|| format!("Divisão não encontrada: {id}"))
    }

    pub(super) fn get_split(&self, id: &str) -> Result<Value, String> {
        let state = self.lock_state();
        let split = &state.splits[Self::split_idx(&state, id)?];
        Ok(split_view(split, &state.tasks))
    }

    /// `create_split {projectId, title, brief, workers: [executorCommand], planner?, parts?,
    /// maxParts?, autoIntegrate?, start?}`. With `parts` the planner is skipped.
    pub(super) fn create_split(self: &Arc<Self>, p: &Value) -> Result<Value, String> {
        let project_id = req(p, "projectId")?.to_string();
        let title = req(p, "title")?.to_string();
        let brief = str_arg(p, "brief").unwrap_or("").to_string();
        let actor = str_arg(p, "actor").unwrap_or("operador").to_string();
        let workers: Vec<String> = p
            .get("workers")
            .and_then(Value::as_array)
            .ok_or("Informe os agentes (workers)")?
            .iter()
            .map(|w| normalize_executor(w.as_str().unwrap_or("")))
            .collect::<Result<_, _>>()?;
        if workers.is_empty() || workers.len() > MAX_WORKERS {
            return Err(format!("Use de 1 a {MAX_WORKERS} agentes"));
        }
        let given = p
            .get("parts")
            .map(|v| parts_from_json(&json!({ "parts": v })));
        let planner = match (&given, str_arg(p, "planner")) {
            (Some(_), _) => "manual".to_string(),
            (None, Some(cmd)) => normalize_executor(cmd)?,
            (None, None) => workers[0].clone(),
        };
        let max_parts = p
            .get("maxParts")
            .and_then(Value::as_u64)
            .map(|n| n as usize)
            .unwrap_or(workers.len().max(MIN_PARTS))
            .clamp(MIN_PARTS, MAX_PARTS);
        if let Some(parts) = &given {
            if parts.len() < MIN_PARTS || parts.len() > MAX_PARTS {
                return Err(format!("Divida em {MIN_PARTS} a {MAX_PARTS} partes"));
            }
        }
        let split = {
            let _ops = self.lock_ops();
            let mut state = self.lock_state();
            if !state.projects.iter().any(|x| x.id == project_id) {
                return Err("Projeto não encontrado".into());
            }
            let split = Split {
                id: new_id("div"),
                project_id,
                title,
                brief,
                planner,
                workers,
                max_parts,
                plan_status: "planning".into(),
                plan_note: String::new(),
                parts: vec![],
                integration_task_ids: vec![],
                merged_shas: vec![],
                merge_note: String::new(),
                auto_integrate: p
                    .get("autoIntegrate")
                    .and_then(Value::as_bool)
                    .unwrap_or(true),
                created_by: actor.clone(),
                created_at: now(),
            };
            state.splits.push(split.clone());
            self.persist(&state)?;
            split
        };
        let start = p.get("start").and_then(Value::as_bool).unwrap_or(true);
        match given {
            Some(parts) => self.finish_plan(&split.id, Ok(parts), start, &actor)?,
            None => {
                let this = self.clone();
                let id = split.id.clone();
                std::thread::spawn(move || this.run_planner(&id, start, &actor));
            }
        }
        self.get_split(&split.id)
    }

    /// Runs the planner again after a failed plan.
    pub(super) fn plan_split(self: &Arc<Self>, p: &Value) -> Result<Value, String> {
        let id = req(p, "splitId")?.to_string();
        let actor = str_arg(p, "actor").unwrap_or("operador").to_string();
        {
            let _ops = self.lock_ops();
            let mut state = self.lock_state();
            let si = Self::split_idx(&state, &id)?;
            let split = &mut state.splits[si];
            if split.plan_status != "error" {
                return Err("Só dá para planejar de novo quando o plano falhou".into());
            }
            split.plan_status = "planning".into();
            split.plan_note.clear();
            self.persist(&state)?;
        }
        let this = self.clone();
        let sid = id.clone();
        std::thread::spawn(move || this.run_planner(&sid, true, &actor));
        self.get_split(&id)
    }

    fn run_planner(self: &Arc<Self>, split_id: &str, start: bool, actor: &str) {
        let result = (|| -> Result<Vec<(String, String)>, String> {
            let (split, project) = {
                let state = self.lock_state();
                let split = state.splits[Self::split_idx(&state, split_id)?].clone();
                let project = state
                    .projects
                    .iter()
                    .find(|x| x.id == split.project_id)
                    .cloned()
                    .ok_or("Projeto não encontrado")?;
                (split, project)
            };
            let repo = PathBuf::from(&project.repo_root);
            let base = git::resolve_commit(&repo, &project.base_ref)?;
            let checkout = self
                .root
                .join("checkouts")
                .join(format!("{split_id}-plano"));
            let evidence = self.root.join("evidence").join(split_id);
            let _ = std::fs::create_dir_all(&evidence);
            let log = evidence.join("planner.log");
            let _ = git::git(
                &repo,
                &["worktree", "remove", "--force", &checkout.to_string_lossy()],
            );
            git::git(
                &repo,
                &[
                    "worktree",
                    "add",
                    "--detach",
                    &checkout.to_string_lossy(),
                    &base,
                ],
            )?;
            let timeout = Duration::from_secs(project.executor_timeout_secs);
            let planned = if let Some(spec) = split.planner.strip_prefix("native:") {
                native::parse(spec).and_then(|spec| {
                    // The planner is not a task: a quota stop is reported as an error here.
                    native::review(
                        &spec,
                        &checkout,
                        plan_prompt(&split),
                        &log,
                        timeout,
                        &native::Resume::default(),
                    )
                    .map(|said| parse_parts(&said))
                    .map_err(|e| e.message())
                })
            } else if let Some(command) = split.planner.strip_prefix("test:") {
                let plan_file = evidence.join("plan.json");
                let _ = std::fs::remove_file(&plan_file);
                let envs = [
                    ("ORQ_BRIEF", split.brief.clone()),
                    ("ORQ_TITLE", split.title.clone()),
                    ("ORQ_PLAN", plan_file.to_string_lossy().into_owned()),
                    ("ORQ_MAX_PARTS", split.max_parts.to_string()),
                ];
                git::run_shell(command, &checkout, &envs, &log, timeout).and_then(|r| {
                    if r.exit_code != Some(0) {
                        return Err(format!("Planejador terminou com código {:?}", r.exit_code));
                    }
                    let v: Value = std::fs::read(&plan_file)
                        .ok()
                        .and_then(|b| serde_json::from_slice(&b).ok())
                        .unwrap_or(Value::Null);
                    Ok(parts_from_json(&v))
                })
            } else {
                Err("Planejador inválido".into())
            };
            // The planner only reads: edits would mean it did part of the work unseen.
            let edited = git::status(&checkout, true).unwrap_or_default();
            let _ = git::git(
                &repo,
                &["worktree", "remove", "--force", &checkout.to_string_lossy()],
            );
            let _ = std::fs::remove_dir_all(&checkout);
            let _ = git::git(&repo, &["worktree", "prune"]);
            if !edited.trim().is_empty() {
                return Err(format!(
                    "O planejador alterou arquivos versionados, o que não é permitido: {}",
                    edited.trim()
                ));
            }
            let mut parts = planned?;
            if parts.len() < MIN_PARTS {
                return Err(format!(
                    "O planejador devolveu {} parte(s); são necessárias pelo menos {MIN_PARTS} no formato \"PARTE: título\"",
                    parts.len()
                ));
            }
            parts.truncate(split.max_parts);
            Ok(parts)
        })();
        if let Err(e) = self.finish_plan(split_id, result, start, actor) {
            tracing::warn!("Divisão {split_id}: {e}");
        }
    }

    /// Records the plan and creates (and starts) one task per part.
    fn finish_plan(
        self: &Arc<Self>,
        split_id: &str,
        planned: Result<Vec<(String, String)>, String>,
        start: bool,
        actor: &str,
    ) -> Result<(), String> {
        let task_ids = {
            let _ops = self.lock_ops();
            let mut state = self.lock_state();
            let si = Self::split_idx(&state, split_id)?;
            let parts = match planned {
                Ok(parts) => parts,
                Err(e) => {
                    state.splits[si].plan_status = "error".into();
                    state.splits[si].plan_note = e;
                    return self.persist(&state);
                }
            };
            let workers = state.splits[si].workers.clone();
            state.splits[si].parts = parts
                .into_iter()
                .enumerate()
                .map(|(i, (title, brief))| SplitPart {
                    title,
                    brief,
                    executor: workers[i % workers.len()].clone(),
                    task_id: None,
                })
                .collect();
            let split = state.splits[si].clone();
            let mut ids = vec![];
            for (i, part) in split.parts.iter().enumerate() {
                let command = part
                    .executor
                    .strip_prefix("test:")
                    .unwrap_or(&part.executor)
                    .to_string();
                let mut task = Self::insert_task(
                    &mut state,
                    &split.project_id,
                    format!("{} · {}", split.title, part.title),
                    part_brief(&split, i, part),
                    actor,
                    None,
                    Some(command.as_str()),
                )?;
                let ti = Self::task_idx(&state, &task.id)?;
                state.tasks[ti].split_id = Some(split.id.clone());
                state.tasks[ti].candidate_label = format!("Parte {}", i + 1);
                task.split_id = Some(split.id.clone());
                state.splits[si].parts[i].task_id = Some(task.id.clone());
                ids.push(task.id);
            }
            state.splits[si].plan_status = "planned".into();
            state.splits[si].plan_note = format!("{} partes", ids.len());
            self.persist(&state)?;
            ids
        };
        if start {
            for id in task_ids {
                self.start(&json!({ "taskId": id, "actor": actor }))?;
            }
        }
        Ok(())
    }

    /// Called when a part is verified: merges the parts once all of them are.
    pub(super) fn auto_integrate_split(self: &Arc<Self>, split_id: &str) {
        let wanted = {
            let state = self.lock_state();
            let Ok(si) = Self::split_idx(&state, split_id) else {
                return;
            };
            let split = &state.splits[si];
            split.auto_integrate && split_status(split, &state.tasks) == "ready_to_merge"
        };
        if wanted {
            if let Err(e) =
                self.integrate_split(&json!({ "splitId": split_id, "actor": "supervisor" }))
            {
                tracing::warn!("Divisão {split_id}: {e}");
            }
        }
    }

    /// `integrate_split {splitId}`: merges the verified part SHAs, in part order, into a new
    /// integration task and delivers the result for verification and the user's approval.
    pub(super) fn integrate_split(self: &Arc<Self>, p: &Value) -> Result<Value, String> {
        let split_id = req(p, "splitId")?.to_string();
        let actor = str_arg(p, "actor").unwrap_or("operador").to_string();
        let (task_id, parts) = {
            let _ops = self.lock_ops();
            let mut state = self.lock_state();
            let si = Self::split_idx(&state, &split_id)?;
            let split = state.splits[si].clone();
            if split.plan_status != "planned" {
                return Err("A divisão ainda não tem um plano".into());
            }
            let mut parts = vec![];
            let mut missing = vec![];
            for (i, part) in split.parts.iter().enumerate() {
                let t = part
                    .task_id
                    .as_deref()
                    .and_then(|id| state.tasks.iter().find(|t| t.id == id));
                match t.and_then(|t| part_done(t.stage).then(|| t.current_delivery()).flatten()) {
                    Some(d) => parts.push((i + 1, part.title.clone(), d.head_sha.clone())),
                    None => missing.push(format!("Parte {}", i + 1)),
                }
            }
            if !missing.is_empty() {
                return Err(format!(
                    "Ainda faltam entregas verificadas: {}",
                    missing.join(", ")
                ));
            }
            let shas: Vec<String> = parts.iter().map(|p| p.2.clone()).collect();
            let open_integration = split
                .integration_task_ids
                .last()
                .and_then(|id| state.tasks.iter().position(|t| &t.id == id));
            if let Some(ii) = open_integration {
                if split.merged_shas == shas && state.tasks[ii].stage != Stage::Discarded {
                    return Ok(
                        json!({ "duplicate": true, "split": split_view(&split, &state.tasks) }),
                    );
                }
                if !matches!(state.tasks[ii].stage, Stage::Discarded | Stage::Integrated) {
                    Self::transition(
                        &mut state,
                        ii,
                        Stage::Discarded,
                        "Substituída por uma nova integração das partes",
                        &actor,
                        None,
                    );
                }
            }
            let task = Self::insert_task(
                &mut state,
                &split.project_id,
                format!("{} · integração", split.title),
                format!(
                    "Junta as partes verificadas de \"{}\":\n{}",
                    split.title,
                    parts
                        .iter()
                        .map(|(n, t, sha)| format!("- Parte {n}: {t} ({})", short(sha)))
                        .collect::<Vec<_>>()
                        .join("\n")
                ),
                &actor,
                None,
                Some("external"),
            )?;
            let ti = Self::task_idx(&state, &task.id)?;
            state.tasks[ti].split_id = Some(split_id.clone());
            state.tasks[ti].candidate_label = "Integração".into();
            state.splits[si].integration_task_ids.push(task.id.clone());
            state.splits[si].merged_shas = shas;
            state.splits[si].merge_note.clear();
            self.persist(&state)?;
            (task.id, parts)
        };
        self.start(&json!({ "taskId": task_id, "actor": actor }))?;
        let _ops = self.lock_ops();
        let worktree = {
            let state = self.lock_state();
            let idx = Self::task_idx(&state, &task_id)?;
            state.tasks[idx]
                .worktree
                .clone()
                .ok_or("Integração sem worktree")?
        };
        let wt = Path::new(&worktree.path);
        for (n, title, sha) in &parts {
            let message = format!("Parte {n}: {title}");
            let merged = git::git(
                wt,
                &[
                    "-c",
                    "user.name=Orquestração",
                    "-c",
                    "user.email=orquestracao@local",
                    "merge",
                    "--no-ff",
                    "--no-edit",
                    "-m",
                    &message,
                    sha,
                ],
            );
            if merged.is_err() {
                let conflicts = git::git(wt, &["diff", "--name-only", "--diff-filter=U"])
                    .unwrap_or_default()
                    .lines()
                    .map(str::to_string)
                    .collect::<Vec<_>>();
                let _ = git::git(wt, &["merge", "--abort"]);
                let reason = if conflicts.is_empty() {
                    format!("Não deu para juntar a Parte {n} ({title}) com as anteriores")
                } else {
                    format!(
                        "Conflito ao juntar a Parte {n} ({title}) com as anteriores em: {}",
                        conflicts.join(", ")
                    )
                };
                let mut state = self.lock_state();
                let si = Self::split_idx(&state, &split_id)?;
                state.splits[si].merge_note = reason.clone();
                let idx = Self::task_idx(&state, &task_id)?;
                Self::transition(&mut state, idx, Stage::Blocked, &reason, "supervisor", None);
                self.persist(&state)?;
                return Ok(split_view(&state.splits[si], &state.tasks));
            }
        }
        let summary = format!(
            "Partes juntadas em ordem: {}",
            parts
                .iter()
                .map(|(n, t, sha)| format!("Parte {n} {t} ({})", short(sha)))
                .collect::<Vec<_>>()
                .join("; ")
        );
        self.record_delivery_locked(
            &task_id,
            1,
            &json!({ "summary": summary, "claimedStatus": "done" }),
            "integração das partes",
        )?;
        let state = self.lock_state();
        let si = Self::split_idx(&state, &split_id)?;
        Ok(split_view(&state.splits[si], &state.tasks))
    }
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn parses_planner_parts() {
        let said = "Plano:\nPARTE: API de cupons\ncrie src/cupom.rs\n\n**Parte 2: Tela de cupons**\nsrc/ui/cupom.tsx\nparte final sem título\nPARTE 3:   \n";
        let parts = parse_parts(said);
        assert_eq!(parts.len(), 2);
        assert_eq!(
            parts[0],
            ("API de cupons".into(), "crie src/cupom.rs".into())
        );
        assert_eq!(parts[1].0, "Tela de cupons");
        assert!(parts[1].1.contains("src/ui/cupom.tsx"));
        assert!(parse_parts("Partes do sistema: várias").is_empty());
    }
}
