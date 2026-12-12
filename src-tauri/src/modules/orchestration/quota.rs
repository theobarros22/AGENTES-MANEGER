//! Pausa por cota: quando a conta ativa do serviço do agente esgota a cota, a tarefa para onde
//! está (`Stage::QuotaPaused`), sem gastar tentativa e sem passar para outra conta.
//!
//! Regras (contrato que os testes cobrem):
//! - O ponto de retomada guarda tentativa, papel, SHA em revisão, HEAD do branch, conversa do
//!   agente e a conta que esgotou. Edições não commitadas ficam na worktree da tarefa.
//! - Retomada automática só na MESMA conta: quando o horário de renovação informado pelo
//!   cliente passa (ou, sem horário, em verificações espaçadas) e essa conta continua ativa.
//!   Se a conta ativa mudou, a tarefa espera a pessoa clicar em Retomar.
//! - Retomada manual: a pessoa clica em Retomar (conta ativa atual) ou escolhe uma conta do
//!   serviço, que é ativada por esse clique. O supervisor nunca troca de conta sozinho.
//! - Reserva por chave de API: só quando a pessoa ligou e cadastrou a própria chave. Nesse caso
//!   a tarefa não pausa: continua na mesma tentativa pela chave (cobrança por uso).
use super::*;
use std::sync::RwLock;

pub type NoticeHook = Arc<dyn Fn(&Value) + Send + Sync>;
static NOTICE_HOOK: RwLock<Option<NoticeHook>> = RwLock::new(None);

const MAX_NOTICES: usize = 100;
/// Wait a minute past the announced renewal before trying again.
const RESET_MARGIN_MS: i64 = 60_000;
const MAX_BACKOFF_MS: i64 = 6 * 3_600_000;
const TICK: Duration = Duration::from_secs(20);

/// Receives every notice (`quota_paused`, `quota_resumed`, `quota_fallback`), e.g. to send it to
/// the phone. Called outside the orchestration locks; it must not block for long.
pub fn set_notice_hook(hook: NoticeHook) {
    *NOTICE_HOOK.write().unwrap_or_else(|p| p.into_inner()) = Some(hook);
}

fn fire(notices: Vec<Notice>) {
    let hook = NOTICE_HOOK
        .read()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    if let Some(hook) = hook {
        for n in notices {
            hook(&json!(n));
        }
    }
}

/// Quota report of a simulated executor (`ORQ_HANDOFF`) or reviewer (`ORQ_VERDICT`):
/// `{"service", "account", "accountId", "sessionId", "resetsAt" (unix s or ms)}`.
pub fn hit_from(v: &Value) -> native::QuotaHit {
    let text = |k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    native::QuotaHit {
        service: text("service").unwrap_or_else(|| "simulado".into()),
        account_id: text("accountId"),
        account_label: text("account").unwrap_or_default(),
        session_id: text("sessionId"),
        resets_at: v.get("resetsAt").and_then(Value::as_f64).map(|x| {
            if x > 1e12 {
                x as i64
            } else {
                (x * 1000.0) as i64
            }
        }),
    }
}

/// How the current run of this attempt/role resumes (`ORQ_RESUME_MODE` for simulated agents):
/// empty, `same_account`, `account:<nome>` or `api_key`.
pub fn resume_mode(task: &Task, attempt: u32, role_index: usize) -> String {
    task.resumed_pause(attempt, role_index)
        .and_then(|p| p.resumed_with.clone())
        .unwrap_or_default()
}

pub fn open_pauses(tasks: &[Task]) -> Value {
    json!(tasks
        .iter()
        .filter(|t| t.stage == Stage::QuotaPaused)
        .filter_map(|t| t.open_pause().map(|p| json!({
            "taskId": t.id, "title": t.title, "teamId": t.team_id,
            "comparisonId": t.comparison_id, "pause": p,
        })))
        .collect::<Vec<_>>())
}

pub fn start_ticker(orch: &Arc<Orchestrator>) {
    let weak = Arc::downgrade(orch);
    let _ = std::thread::Builder::new()
        .name("orq-quota".into())
        .spawn(move || loop {
            let Some(orch) = weak.upgrade() else { break };
            let _ = orch.quota_tick();
            drop(orch);
            std::thread::sleep(TICK);
        });
}

fn is_native(service: &str) -> bool {
    native::PROVIDERS.contains(&service)
}

fn with_label(with: &str) -> String {
    match with {
        "same_account" => "mesma conta".into(),
        "api_key" => "chave de API (reserva)".into(),
        other => other
            .strip_prefix("account:")
            .map(|l| format!("conta {l}"))
            .unwrap_or_else(|| other.to_string()),
    }
}

/// Active native profile of `service` in a supervisor snapshot: (id, label).
fn active_account(snapshot: &Value, service: &str) -> Option<(String, String)> {
    snapshot["profiles"].as_array()?.iter().find_map(|p| {
        (p["provider"] == service && p["enabled"].as_bool().unwrap_or(p["enabled"] == 1)).then(
            || {
                (
                    p["id"].as_str().unwrap_or_default().to_string(),
                    p["label"].as_str().unwrap_or_default().to_string(),
                )
            },
        )
    })
}

impl Orchestrator {
    fn push_notice(
        state: &mut State,
        kind: &str,
        task: &Task,
        pause: &QuotaPause,
        message: String,
    ) -> Notice {
        let seq = state.next_seq.max(1);
        state.next_seq = seq + 1;
        let notice = Notice {
            seq,
            kind: kind.into(),
            task_id: task.id.clone(),
            title: task.title.clone(),
            service: pause.service.clone(),
            account: pause.account_label.clone(),
            resets_at: pause.resets_at,
            message,
            at: now(),
        };
        state.notices.push(notice.clone());
        let excess = state.notices.len().saturating_sub(MAX_NOTICES);
        state.notices.drain(..excess);
        notice
    }

    /// Decrypted API key of the reserve, only when the user turned it on.
    fn api_key(&self, service: &str) -> Option<String> {
        let enc = {
            let state = self.lock_state();
            state
                .quota_policy
                .api_reserve
                .get(service)
                .filter(|r| r.enabled && !r.key_enc.is_empty())
                .map(|r| r.key_enc.clone())
        }?;
        crate::utils::crypto::decrypt_string(&enc).ok()
    }

    /// Account and conversation for the next run of this attempt/role.
    pub(super) fn resume_for(
        &self,
        task: &Task,
        attempt: u32,
        role_index: usize,
    ) -> native::Resume {
        match task.resumed_pause(attempt, role_index) {
            None => native::Resume::default(),
            Some(p) if p.resumed_with.as_deref() == Some("api_key") => native::Resume {
                api_key: self.api_key(&p.service),
                ..Default::default()
            },
            Some(p) => native::Resume {
                session_id: p.session_id.clone(),
                account_id: p.account_id.clone(),
                api_key: None,
            },
        }
    }

    /// An agent's account ran out: pause the task (or continue on the API key reserve).
    /// Caller holds `ops`.
    pub(super) fn on_quota_locked(
        self: &Arc<Self>,
        task_id: &str,
        attempt: u32,
        role_index: usize,
        sha: Option<String>,
        hit: native::QuotaHit,
    ) {
        let expected = if role_index == 0 {
            Stage::Running
        } else {
            Stage::TeamReview
        };
        let (worktree, on_api) = {
            let state = self.lock_state();
            let Ok(idx) = Self::task_idx(&state, task_id) else {
                return;
            };
            let t = &state.tasks[idx];
            if t.stage != expected || t.attempt != attempt {
                return; // discarded, re-attempted or superseded meanwhile
            }
            (
                t.worktree.clone(),
                resume_mode(t, attempt, role_index) == "api_key",
            )
        };
        let head = worktree.and_then(|w| git::head(Path::new(&w.path)).ok());
        // The reserve is used once per stop; a limit on the paid key itself pauses.
        let use_api = !on_api && self.api_key(&hit.service).is_some();
        let (notice, project, team_id) = {
            let mut state = self.lock_state();
            let Ok(idx) = Self::task_idx(&state, task_id) else {
                return;
            };
            let at = now();
            let checks = state.tasks[idx]
                .quota_pauses
                .last()
                .filter(|p| {
                    p.attempt == attempt
                        && p.role_index == role_index
                        && p.resumed_by.as_deref() == Some("supervisor")
                })
                .map(|p| p.checks + 1)
                .unwrap_or(0);
            let recheck_ms = state.quota_policy.recheck_minutes.max(1) as i64 * 60_000;
            let next_check_at = match hit.resets_at {
                Some(r) if r > at => r + RESET_MARGIN_MS,
                _ => at + (recheck_ms << checks.min(8)).min(MAX_BACKOFF_MS),
            };
            let reason = native::quota_reason(&hit);
            let mut pause = QuotaPause {
                id: new_id("pau"),
                service: hit.service.clone(),
                account_id: hit.account_id.clone(),
                account_label: hit.account_label.clone(),
                resume: expected,
                attempt,
                role_index,
                sha: sha.clone(),
                head_sha: head,
                session_id: hit.session_id.clone(),
                resets_at: hit.resets_at,
                next_check_at,
                checks,
                message: String::new(),
                paused_at: at,
                resumed_at: None,
                resumed_by: None,
                resumed_with: None,
            };
            let (to, kind, message) = if use_api {
                pause.resumed_at = Some(at);
                pause.resumed_by = Some("reserva".into());
                pause.resumed_with = Some("api_key".into());
                (
                    expected,
                    "quota_fallback",
                    format!("{reason} Continuando com a chave de API (reserva ligada)."),
                )
            } else {
                (
                    Stage::QuotaPaused,
                    "quota_paused",
                    format!(
                        "{reason} Retoma sozinha quando a cota dessa conta renovar, ou clique em Retomar."
                    ),
                )
            };
            pause.message = message.clone();
            state.tasks[idx].quota_pauses.push(pause.clone());
            Self::transition(&mut state, idx, to, &message, "supervisor", None);
            let task = state.tasks[idx].clone();
            let notice = Self::push_notice(&mut state, kind, &task, &pause, message);
            let _ = self.persist(&state);
            (notice, Self::project_of(&state, &task).ok(), task.team_id)
        };
        fire(vec![notice]);
        if use_api {
            self.restart_after_pause(task_id, attempt, role_index, sha, project, team_id);
        }
    }

    fn restart_after_pause(
        self: &Arc<Self>,
        task_id: &str,
        attempt: u32,
        role_index: usize,
        sha: Option<String>,
        project: Option<Project>,
        team_id: Option<String>,
    ) {
        if role_index == 0 {
            if let Some(project) = project {
                self.spawn_executor(task_id, attempt, &project);
            }
        } else if let (Some(team_id), Some(sha)) = (team_id, sha) {
            self.start_role_locked(&team_id, role_index, &sha);
        }
    }

    /// Closes the open pause and runs the same attempt/role again. Caller holds `ops`.
    fn resume_paused_locked(
        self: &Arc<Self>,
        task_id: &str,
        actor: &str,
        with: String,
    ) -> Result<Value, String> {
        let (pause, notice, project, team_id) = {
            let mut state = self.lock_state();
            let idx = Self::task_idx(&state, task_id)?;
            if state.tasks[idx].stage != Stage::QuotaPaused {
                return Ok(json!({"duplicate": true, "task": task_view(&state.tasks[idx])}));
            }
            let Some(pi) = state.tasks[idx]
                .quota_pauses
                .iter()
                .rposition(|p| p.resumed_at.is_none())
            else {
                return Err("Pausa por cota não encontrada".into());
            };
            let at = now();
            {
                let p = &mut state.tasks[idx].quota_pauses[pi];
                p.resumed_at = Some(at);
                p.resumed_by = Some(actor.to_string());
                p.resumed_with = Some(with.clone());
            }
            let pause = state.tasks[idx].quota_pauses[pi].clone();
            let reason = format!(
                "Retomada após a cota de {}: {}, tentativa {} continua",
                pause.service,
                with_label(&with),
                pause.attempt
            );
            Self::transition(&mut state, idx, pause.resume, &reason, actor, None);
            let task = state.tasks[idx].clone();
            let notice = Self::push_notice(&mut state, "quota_resumed", &task, &pause, reason);
            self.persist(&state)?;
            (
                pause,
                notice,
                Self::project_of(&state, &task).ok(),
                task.team_id,
            )
        };
        fire(vec![notice]);
        self.restart_after_pause(
            task_id,
            pause.attempt,
            pause.role_index,
            pause.sha.clone(),
            project,
            team_id,
        );
        let state = self.lock_state();
        let idx = Self::task_idx(&state, task_id)?;
        Ok(json!({"duplicate": false, "task": task_view(&state.tasks[idx])}))
    }

    /// Manual resume: now, on the active account, on an account the user picks (activated by
    /// this click) or on the API key reserve.
    pub(super) fn resume_quota(self: &Arc<Self>, p: &Value) -> Result<Value, String> {
        let task_id = req(p, "taskId")?.to_string();
        let actor = str_arg(p, "actor").unwrap_or("operador").to_string();
        let profile_id = str_arg(p, "profileId").map(str::to_string);
        let use_api = p.get("useApiKey").and_then(Value::as_bool).unwrap_or(false);
        let _ops = self.lock_ops();
        let pause = {
            let state = self.lock_state();
            let idx = Self::task_idx(&state, &task_id)?;
            let task = &state.tasks[idx];
            if task.stage != Stage::QuotaPaused {
                return Ok(json!({"duplicate": true, "task": task_view(task)}));
            }
            task.open_pause()
                .cloned()
                .ok_or("Pausa por cota não encontrada")?
        };
        let with = if use_api {
            if self.api_key(&pause.service).is_none() {
                return Err(format!(
                    "Ligue a reserva e cadastre a chave de API de {} antes",
                    pause.service
                ));
            }
            "api_key".to_string()
        } else if !is_native(&pause.service) {
            "same_account".to_string()
        } else {
            if let Some(pid) = &profile_id {
                // The user's own click activates this account (one active per service).
                native::call(json!({"action": "update", "id": pid, "enabled": true}))?;
            }
            let snapshot = native::call(json!({"action": "snapshot"}))?;
            match active_account(&snapshot, &pause.service) {
                Some((id, _)) if Some(&id) == pause.account_id.as_ref() => "same_account".into(),
                Some((_, label)) => format!("account:{label}"),
                None => {
                    return Err(format!(
                        "Nenhuma conta ativa de {}. Ative uma conta na página Agentes",
                        pause.service
                    ))
                }
            }
        };
        self.resume_paused_locked(&task_id, &actor, with)
    }

    /// Resumes paused tasks whose limit renewed, on the same account only.
    pub(super) fn quota_tick(self: &Arc<Self>) -> Value {
        let at = now();
        let due: Vec<(String, QuotaPause)> = {
            let state = self.lock_state();
            state
                .tasks
                .iter()
                .filter(|t| t.stage == Stage::QuotaPaused)
                .filter_map(|t| t.open_pause().map(|p| (t.id.clone(), p.clone())))
                .filter(|(_, p)| p.next_check_at <= at)
                .collect()
        };
        if due.is_empty() {
            return json!({"resumed": [], "waiting": []});
        }
        let _ops = self.lock_ops();
        let mut snapshot: Option<Result<Value, String>> = None;
        let (mut resumed, mut waiting) = (vec![], vec![]);
        for (task_id, pause) in due {
            let same = if is_native(&pause.service) {
                let snap = snapshot
                    .get_or_insert_with(|| native::call(json!({"action": "snapshot"})))
                    .as_ref();
                match snap.map(|s| active_account(s, &pause.service)) {
                    Ok(Some((id, _))) if Some(&id) == pause.account_id.as_ref() => Ok(()),
                    Ok(Some((_, label))) => Err(format!(
                        "A conta ativa de {} agora é {label}, não a que pausou. Clique em Retomar para continuar com ela.",
                        pause.service
                    )),
                    Ok(None) => Err(format!(
                        "Sem conta ativa de {}. Ative a conta e clique em Retomar.",
                        pause.service
                    )),
                    Err(e) => Err(format!("Não foi possível consultar as contas: {e}")),
                }
            } else {
                Ok(())
            };
            match same {
                Ok(()) => {
                    if self
                        .resume_paused_locked(&task_id, "supervisor", "same_account".into())
                        .is_ok()
                    {
                        resumed.push(task_id);
                    }
                }
                Err(msg) => {
                    let mut state = self.lock_state();
                    if let Ok(idx) = Self::task_idx(&state, &task_id) {
                        let recheck = state.quota_policy.recheck_minutes.max(1) as i64 * 60_000;
                        if let Some(p) = state.tasks[idx]
                            .quota_pauses
                            .iter_mut()
                            .rev()
                            .find(|p| p.resumed_at.is_none())
                        {
                            p.message = msg;
                            p.next_check_at = at + recheck;
                        }
                        let w = waiting_reason(&state.tasks[idx]);
                        state.tasks[idx].waiting_reason = w;
                        let _ = self.persist(&state);
                    }
                    waiting.push(task_id);
                }
            }
        }
        json!({"resumed": resumed, "waiting": waiting})
    }

    fn policy_view(state: &State) -> Value {
        let services: serde_json::Map<String, Value> = native::PROVIDERS
            .iter()
            .map(|s| {
                let r = state.quota_policy.api_reserve.get(*s);
                (
                    s.to_string(),
                    json!({
                        "apiReserve": r.map(|r| r.enabled).unwrap_or(false),
                        "hasKey": r.map(|r| !r.key_enc.is_empty()).unwrap_or(false),
                        "updatedAt": r.map(|r| r.updated_at),
                    }),
                )
            })
            .collect();
        json!({"recheckMinutes": state.quota_policy.recheck_minutes, "services": services})
    }

    pub(super) fn get_quota_policy(&self) -> Result<Value, String> {
        Ok(Self::policy_view(&self.lock_state()))
    }

    /// `{service, apiReserve?, apiKey?, clearKey?, recheckMinutes?}`. The key is stored encrypted
    /// and never returned.
    pub(super) fn set_quota_policy(&self, p: &Value) -> Result<Value, String> {
        let enc = match str_arg(p, "apiKey").map(str::trim) {
            Some(k) if !(8..=400).contains(&k.len()) => {
                return Err("Chave de API inválida".into());
            }
            Some(k) => Some(crate::utils::crypto::encrypt_string(k)?),
            None => None,
        };
        let _ops = self.lock_ops();
        let mut state = self.lock_state();
        if let Some(m) = p.get("recheckMinutes").and_then(Value::as_u64) {
            if !(5..=720).contains(&m) {
                return Err("Intervalo de verificação deve ficar entre 5 e 720 minutos".into());
            }
            state.quota_policy.recheck_minutes = m;
        }
        if let Some(service) = str_arg(p, "service") {
            if !is_native(service) {
                return Err(format!("Serviço desconhecido: {service}"));
            }
            let r = state
                .quota_policy
                .api_reserve
                .entry(service.to_string())
                .or_default();
            if let Some(enc) = enc {
                r.key_enc = enc;
            }
            if p.get("clearKey").and_then(Value::as_bool) == Some(true) {
                r.key_enc.clear();
                r.enabled = false;
            }
            if let Some(on) = p.get("apiReserve").and_then(Value::as_bool) {
                if on && r.key_enc.is_empty() {
                    return Err("Cadastre a chave de API antes de ligar a reserva".into());
                }
                r.enabled = on;
            }
            r.updated_at = now();
        }
        self.persist(&state)?;
        Ok(Self::policy_view(&state))
    }
}
