//! Executor nativo: a tarefa roda no Claude Code ou no Codex pelo supervisor da PR #5
//! (`native_agents`), com `cwd` na worktree da tarefa e a conta ativa do serviço.
//! Nunca troca de conta: limite de uso da assinatura pausa a tarefa (`Stage::QuotaPaused`),
//! que retoma na mesma conta quando a cota renova ou quando a pessoa manda retomar.
//!
//! O agente só edita arquivos. Quem faz o commit da entrega é este executor, depois que o
//! agente termina; a verificação continua no checkout limpo do SHA entregue.

use super::git;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const PROVIDERS: [&str; 2] = ["claude", "codex"];
const POLL: Duration = Duration::from_secs(2);
const SUMMARY_MAX: usize = 2_000;
/// Início fixo da mensagem de parada por limite de uso; os avisos no celular a reconhecem.
pub const QUOTA_MARK: &str = "Limite de uso da assinatura";

/// The account of the service ran out of quota during a run.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QuotaHit {
    pub service: String,
    pub account_id: Option<String>,
    pub account_label: String,
    pub session_id: Option<String>,
    /// Unix ms when the client said the limit renews.
    pub resets_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RunError {
    Quota(QuotaHit),
    Failed(String),
}

impl From<String> for RunError {
    fn from(e: String) -> Self {
        RunError::Failed(e)
    }
}

impl From<&str> for RunError {
    fn from(e: &str) -> Self {
        RunError::Failed(e.to_string())
    }
}

impl RunError {
    pub fn message(&self) -> String {
        match self {
            RunError::Failed(e) => e.clone(),
            RunError::Quota(q) => quota_reason(q),
        }
    }
}

pub fn quota_reason(q: &QuotaHit) -> String {
    let account = if q.account_label.is_empty() {
        String::new()
    } else {
        format!(" (conta {})", q.account_label)
    };
    format!(
        "{QUOTA_MARK} {}{account} atingido. A tarefa foi pausada onde parou, sem passar para outra conta.",
        q.service
    )
}

/// Where a run picks up after a quota pause, and which account it uses.
#[derive(Debug, Clone, Default)]
pub struct Resume {
    /// Conversation to continue (only on the account that paused).
    pub session_id: Option<String>,
    pub account_id: Option<String>,
    /// The user's paid API key (reserve turned on). Never logged or persisted in clear.
    pub api_key: Option<String>,
}

pub type Bridge = Arc<dyn Fn(Value) -> Result<Value, String> + Send + Sync>;

#[cfg(test)]
pub static TEST_BRIDGE: std::sync::Mutex<Option<(Bridge, Duration)>> = std::sync::Mutex::new(None);

#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub provider: String,
    pub model: String,
}

/// `claude:sonnet` → Spec. Mesmo formato de modelo aceito pelo supervisor nativo.
pub fn parse(spec: &str) -> Result<Spec, String> {
    let (provider, model) = spec
        .split_once(':')
        .ok_or("Executor nativo deve ser native:<claude|codex>:<modelo>")?;
    let provider = provider.trim();
    let model = model.trim();
    if !PROVIDERS.contains(&provider) {
        return Err(format!("Serviço nativo desconhecido: {provider}"));
    }
    let valid_model = !model.is_empty()
        && model.len() <= 120
        && model
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        && model
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._:/-".contains(c));
    if !valid_model {
        return Err("Informe o identificador exato do modelo nativo".into());
    }
    Ok(Spec {
        provider: provider.into(),
        model: model.into(),
    })
}

pub fn prompt(
    title: &str,
    brief: &str,
    attempt: u32,
    last_reason: &str,
    answers: &str,
    resumed: bool,
) -> String {
    let mut out = format!(
        "Tarefa: {title}\n\n{}\n\n\
         Regras desta execução:\n\
         - Trabalhe só nesta pasta (uma worktree git separada para esta tarefa).\n\
         - Edite os arquivos necessários. NÃO faça commit nem push: o supervisor faz o commit quando você terminar.\n\
         - Ao final, escreva um resumo curto do que mudou e do que ficou pendente.\n\
         - Se precisar de uma decisão do usuário antes de editar, não edite nada e termine com uma linha \
         `PERGUNTA: <sua pergunta>` e, se houver alternativas, `OPCOES: <a> | <b>`.",
        if brief.trim().is_empty() { title } else { brief.trim() }
    );
    if !answers.trim().is_empty() {
        out.push_str(&format!(
            "\n\nRespostas do usuário às suas perguntas:\n{}",
            answers.trim()
        ));
    }
    if resumed {
        out.push_str(
            "\n\nEsta execução retoma um trabalho pausado porque a cota da conta acabou. \
             Os arquivos que você já alterou continuam nesta pasta: confira o estado atual \
             antes de continuar e não refaça o que já está pronto.",
        );
    }
    if attempt > 1 && !last_reason.trim().is_empty() {
        out.push_str(&format!(
            "\n\nEsta é a tentativa {attempt}. Motivo da anterior não ter sido aceita: {last_reason}"
        ));
    }
    out
}

fn default_bridge() -> Result<(Bridge, Duration), String> {
    #[cfg(test)]
    if let Some(b) = TEST_BRIDGE.lock().unwrap().clone() {
        return Ok(b);
    }
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let rt = Arc::new(rt);
    let bridge: Bridge =
        Arc::new(move |payload| rt.block_on(crate::modules::native_agents::execute(payload)));
    Ok((bridge, POLL))
}

/// One request to the native supervisor (accounts snapshot, activate an account). Runs on its
/// own thread so it never nests inside the caller's async runtime.
pub fn call(payload: Value) -> Result<Value, String> {
    let (bridge, _) = default_bridge()?;
    std::thread::spawn(move || bridge(payload))
        .join()
        .map_err(|_| "Supervisor nativo falhou".to_string())?
}

pub struct Outcome {
    pub handoff: Value,
    pub job_id: String,
}

/// Roda o agente, espera terminar e faz o commit das alterações na worktree.
pub fn run(
    spec: &Spec,
    worktree: &Path,
    prompt: String,
    commit_message: &str,
    log: &Path,
    timeout: Duration,
    resume: &Resume,
) -> Result<Outcome, RunError> {
    let (bridge, poll) = default_bridge()?;
    run_with(
        &bridge,
        poll,
        spec,
        worktree,
        prompt,
        commit_message,
        log,
        timeout,
        resume,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_with(
    bridge: &Bridge,
    poll: Duration,
    spec: &Spec,
    worktree: &Path,
    prompt: String,
    commit_message: &str,
    log: &Path,
    timeout: Duration,
    resume: &Resume,
) -> Result<Outcome, RunError> {
    let (output, job_id) = run_job(
        bridge, poll, spec, worktree, prompt, true, log, timeout, resume,
    )?;
    if git::status(worktree, false)?.is_empty() {
        // No edits: the agent may have stopped to ask the user a decision (ask_user).
        let said = summary(&output);
        if let Some((question, options)) = parse_question(&said) {
            return Ok(Outcome {
                handoff: json!({
                    "summary": super::tail(&said, SUMMARY_MAX),
                    "question": question,
                    "options": options,
                }),
                job_id,
            });
        }
        return Err(RunError::Failed(
            "O agente terminou sem alterar arquivos".into(),
        ));
    }
    git::git(worktree, &["add", "-A"])?;
    let name = format!("user.name=Agente {}", spec.provider);
    git::git(
        worktree,
        &[
            "-c",
            &name,
            "-c",
            "user.email=agente@agentes-maneger.local",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "-m",
            commit_message,
        ],
    )?;
    Ok(Outcome {
        handoff: json!({
            "summary": super::tail(&summary(&output), SUMMARY_MAX),
            "claimedStatus": "done",
        }),
        job_id,
    })
}

/// Read-only run used by reviewer/QA roles: no edit permission, nothing is committed.
pub fn review(
    spec: &Spec,
    cwd: &Path,
    prompt: String,
    log: &Path,
    timeout: Duration,
    resume: &Resume,
) -> Result<String, RunError> {
    let (bridge, poll) = default_bridge()?;
    run_job(
        &bridge, poll, spec, cwd, prompt, false, log, timeout, resume,
    )
    .map(|(out, _)| summary(&out))
}

/// `PERGUNTA: ...` (+ optional `OPCOES: a | b`) in what the agent said.
pub fn parse_question(said: &str) -> Option<(String, Vec<String>)> {
    let mut question = None;
    let mut options = vec![];
    for line in said.lines() {
        let line = line.trim().trim_start_matches(['*', '-', ' ']);
        let upper = line.to_uppercase();
        if let Some(rest) = upper
            .strip_prefix("PERGUNTA:")
            .map(|_| &line["PERGUNTA:".len()..])
        {
            question = Some(rest.trim().to_string());
        } else if upper.starts_with("OPCOES:") || upper.starts_with("OPÇÕES:") {
            let rest = line.split_once(':').map(|x| x.1).unwrap_or("");
            options = rest
                .split('|')
                .map(|o| o.trim().to_string())
                .filter(|o| !o.is_empty())
                .take(4)
                .collect();
        }
    }
    question.filter(|q| !q.is_empty()).map(|q| (q, options))
}

/// O supervisor nativo roda uma execução por vez. Tarefas deste app esperam a vez aqui
/// (Comparar e Equipes iniciam vários agentes juntos) em vez de falhar como "ocupado".
static NATIVE_TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[allow(clippy::too_many_arguments)]
fn run_job(
    bridge: &Bridge,
    poll: Duration,
    spec: &Spec,
    worktree: &Path,
    prompt: String,
    edits: bool,
    log: &Path,
    timeout: Duration,
    resume: &Resume,
) -> Result<(String, String), RunError> {
    let deadline = Instant::now() + timeout;
    let _ = std::fs::write(
        log,
        format!(
            "agente nativo {}/{} · aguardando a vez (um agente nativo por vez)\n",
            spec.provider, spec.model
        ),
    );
    let _turn = loop {
        match NATIVE_TURN.try_lock() {
            Ok(guard) => break guard,
            Err(std::sync::TryLockError::Poisoned(p)) => break p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => {
                if Instant::now() >= deadline {
                    return Err(RunError::Failed(format!(
                        "Agente nativo esperou {}s pela vez sem começar",
                        timeout.as_secs()
                    )));
                }
                std::thread::sleep(poll);
            }
        }
    };
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match run_job_once(
            bridge,
            poll,
            spec,
            worktree,
            prompt.clone(),
            edits,
            log,
            remaining,
            resume,
        ) {
            // Uma execução de fora deste app (página Agentes) ocupa o supervisor: espera e tenta de novo.
            Err(RunError::Failed(e)) if e == BUSY && Instant::now() < deadline => {
                let _ = std::fs::write(
                    log,
                    format!(
                        "agente nativo {}/{} · supervisor ocupado por outra execução; aguardando\n",
                        spec.provider, spec.model
                    ),
                );
                std::thread::sleep(poll * 5);
            }
            other => return other,
        }
    }
}

const BUSY: &str = "Já existe uma tarefa nativa em execução; tente de novo depois";

#[allow(clippy::too_many_arguments)]
fn run_job_once(
    bridge: &Bridge,
    poll: Duration,
    spec: &Spec,
    worktree: &Path,
    prompt: String,
    edits: bool,
    log: &Path,
    timeout: Duration,
    resume: &Resume,
) -> Result<(String, String), RunError> {
    let mut request = json!({
        "action": "run",
        "provider": spec.provider,
        "model": spec.model,
        "cwd": worktree.to_string_lossy(),
        "prompt": prompt,
        "edits": edits,
    });
    if let Some(key) = &resume.api_key {
        request["auth"] = json!("api_key");
        request["apiKey"] = json!(key);
    } else if let (Some(sid), Some(account)) = (&resume.session_id, &resume.account_id) {
        // The supervisor continues this conversation only if `account` is still the active one.
        request["resumeSession"] = json!(sid);
        request["resumeProfile"] = json!(account);
    }
    let started = bridge(request)?;
    let job_id = started
        .get("id")
        .and_then(Value::as_str)
        .ok_or("O supervisor nativo não devolveu o id da execução")?
        .to_string();
    let deadline = Instant::now() + timeout;
    let (status, output, job) = loop {
        std::thread::sleep(poll);
        let job = bridge(json!({ "action": "job", "id": job_id }))?;
        let output = job
            .get("output")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let _ = std::fs::write(
            log,
            format!(
                "agente nativo {}/{} · execução {job_id}\n{output}",
                spec.provider, spec.model
            ),
        );
        let status = job
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if status != "queued" && status != "running" {
            break (status, output, job);
        }
        if Instant::now() >= deadline {
            let _ = bridge(json!({ "action": "cancel", "id": job_id }));
            return Err(RunError::Failed(format!(
                "Agente nativo excedeu {}s; execução cancelada",
                timeout.as_secs()
            )));
        }
    };
    match status.as_str() {
        "completed" => {}
        "quota" => {
            let text = |k: &str| {
                job.get(k)
                    .and_then(Value::as_str)
                    .filter(|v| !v.is_empty())
                    .map(str::to_string)
            };
            return Err(RunError::Quota(QuotaHit {
                service: spec.provider.clone(),
                account_id: text("profile_id"),
                account_label: text("profile_label").unwrap_or_default(),
                session_id: text("session_id"),
                resets_at: job
                    .get("quota_resets_at")
                    .and_then(Value::as_f64)
                    .map(|s| (s * 1000.0) as i64),
            }));
        }
        "no_accounts" => {
            return Err(RunError::Failed(format!(
                "Nenhuma conta ativa de {} na página Agentes",
                spec.provider
            )))
        }
        "busy" => return Err(RunError::Failed(BUSY.into())),
        other => {
            return Err(RunError::Failed(format!(
                "Agente nativo terminou com estado {other}"
            )))
        }
    }
    Ok((output, job_id))
}

/// Só o que o agente disse (linhas `[output]` do supervisor), sem status nem diagnóstico.
pub fn summary(output: &str) -> String {
    // Each supervisor entry starts with "[tag] "; a message with line breaks continues on the
    // following lines without a tag, and those lines belong to the same entry.
    let mut said: Vec<String> = vec![];
    let mut in_output = false;
    for line in output.lines() {
        if let Some(rest) = line.strip_prefix("[output] ") {
            said.push(rest.to_string());
            in_output = true;
        } else if is_tagged(line) {
            in_output = false;
        } else if in_output {
            if let Some(last) = said.last_mut() {
                last.push('\n');
                last.push_str(line);
            }
        }
    }
    if said.is_empty() {
        output.trim().to_string()
    } else {
        said.join("\n")
    }
}

fn is_tagged(line: &str) -> bool {
    line.strip_prefix('[')
        .and_then(|r| r.split_once("] "))
        .is_some_and(|(tag, _)| {
            !tag.is_empty() && tag.chars().all(|c| c.is_ascii_lowercase() || c == '_')
        })
}
