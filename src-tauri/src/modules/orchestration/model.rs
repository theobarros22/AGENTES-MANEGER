//! Durable records of the P0 orchestration pilot (docs/AGENTSROOM_ORCHESTRATION_PLAN.md §8).
//!
//! Project, task (run), delivery, check, decision and event are distinct records. A decision
//! always names the SHA it applies to, and a check always names the SHA it actually tested.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    /// Canonical Git root (`git rev-parse --show-toplevel`, canonicalized).
    pub repo_root: String,
    /// Ref resolved to the base SHA when a task starts (e.g. `main`, `HEAD`).
    pub base_ref: String,
    /// Verification authorized for this project; runs in a clean checkout of the delivered SHA.
    pub verify_command: String,
    /// Test executor command run inside the task worktree. Empty = external executor that
    /// delivers through the `deliver` action (e.g. the native supervisor from PR #5 later).
    #[serde(default)]
    pub executor_command: String,
    pub verify_timeout_secs: u64,
    pub executor_timeout_secs: u64,
    pub max_attempts: u32,
    /// Only explicit review decisions bound to a SHA may promote a task to integration.
    pub integration_policy: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Queued,
    Running,
    Verifying,
    InReview,
    Fixing,
    Ready,
    Integrated,
    Uncertain,
    Blocked,
    /// Candidate of a comparison that lost to the chosen winner. Terminal.
    Discarded,
    /// Team task: the verified SHA is with the reviewer/QA agents, one role after the other.
    TeamReview,
    /// An agent asked the user a question and waits for the answer (ask_user card).
    WaitingUser,
    /// The active account of the agent's service ran out of quota. The work stopped where it
    /// was, without spending an attempt, and resumes when that same account renews or when
    /// the user resumes it by hand. Never resumed on another account by the supervisor.
    QuotaPaused,
}

impl Stage {
    pub fn label(self) -> &'static str {
        match self {
            Stage::Queued => "Fila",
            Stage::Running => "Em execução",
            Stage::Verifying => "Verificando",
            Stage::InReview => "Em revisão",
            Stage::Fixing => "Em correção",
            Stage::Ready => "Pronta para integrar",
            Stage::Integrated => "Integrada",
            Stage::Uncertain => "Vínculo a reconciliar",
            Stage::Blocked => "Bloqueada",
            Stage::Discarded => "Descartada",
            Stage::TeamReview => "Revisão da equipe",
            Stage::WaitingUser => "Aguardando sua resposta",
            Stage::QuotaPaused => "Pausada por cota",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Worktree {
    pub path: String,
    pub branch: String,
    pub base_sha: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    Running,
    Passed,
    Failed,
    Timeout,
    /// The check could not be trusted (checkout mismatch, sources modified, spawn failure).
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub name: String,
    pub tested_sha: String,
    pub status: CheckStatus,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub duration_ms: u64,
    /// Exclusive detached checkout used for this run (removed afterwards).
    pub checkout_path: String,
    /// Result of the pre/post integrity checks of the versioned sources.
    pub integrity: String,
    pub log_ref: String,
    pub started_at: i64,
    pub finished_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Delivery {
    pub id: String,
    pub schema_version: u32,
    pub attempt: u32,
    pub step_id: String,
    pub base_sha: String,
    pub head_sha: String,
    pub summary: String,
    /// What the implementer claimed. Never used to decide; the measured check decides.
    pub claimed_status: Option<String>,
    pub changed_files: Vec<String>,
    pub diff_stat: String,
    pub diff_ref: String,
    pub pending: Vec<String>,
    pub check: Option<Check>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Approve,
    RequestChanges,
    Integrate,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    pub id: String,
    pub delivery_id: String,
    pub sha: String,
    pub actor: String,
    pub choice: Choice,
    pub note: String,
    pub idempotency_key: String,
    pub at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub brief: String,
    pub stage: Stage,
    pub attempt: u32,
    /// Who executes: `test:<command>` or `external`.
    pub executor: String,
    pub worktree: Option<Worktree>,
    pub deliveries: Vec<Delivery>,
    pub decisions: Vec<Decision>,
    /// Visible cause of the current wait (plan §5: show *why* a run is waiting).
    pub waiting_reason: String,
    pub last_reason: String,
    pub created_at: i64,
    pub updated_at: i64,
    /// Set when the task is one candidate of a "Comparar agentes" round.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comparison_id: Option<String>,
    /// Name of the candidate agent inside its comparison (e.g. "Agente A").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub candidate_label: String,
    /// Set when the task is the shared work item of a team ("Equipes").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team_id: Option<String>,
    /// ask_user cards raised by the agents of this task, answered or not.
    #[serde(default)]
    pub questions: Vec<Question>,
    /// Quota pauses of this task, the open one last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quota_pauses: Vec<QuotaPause>,
    /// Set when the task is one part (or the integration) of a split ("Dividir").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split_id: Option<String>,
}

impl Task {
    pub fn open_pause(&self) -> Option<&QuotaPause> {
        self.quota_pauses.last().filter(|p| p.resumed_at.is_none())
    }
    /// The last pause, resumed, of this attempt/role: tells the next run where to pick up.
    pub fn resumed_pause(&self, attempt: u32, role_index: usize) -> Option<&QuotaPause> {
        self.quota_pauses.last().filter(|p| {
            p.resumed_at.is_some() && p.attempt == attempt && p.role_index == role_index
        })
    }
    pub fn open_question(&self) -> Option<&Question> {
        self.questions.iter().rev().find(|q| q.answer.is_none())
    }
    pub fn current_delivery(&self) -> Option<&Delivery> {
        self.deliveries.last()
    }
    pub fn current_delivery_mut(&mut self) -> Option<&mut Delivery> {
        self.deliveries.last_mut()
    }
}

/// Resume point of a task stopped because the account of its agent ran out of quota.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaPause {
    pub id: String,
    /// `claude`, `codex`, or the service a simulated executor reported.
    pub service: String,
    /// Native profile that ran out (None for simulated executors).
    pub account_id: Option<String>,
    pub account_label: String,
    /// Stage resumed: `running` (implementer) or `team_review` (reviewer/QA role).
    pub resume: Stage,
    /// The same attempt continues: a pause never spends an attempt.
    pub attempt: u32,
    pub role_index: usize,
    /// SHA under review when a role ran out; None while the implementer works.
    pub sha: Option<String>,
    /// Branch HEAD of the task worktree when it stopped (uncommitted edits stay in place).
    pub head_sha: Option<String>,
    /// Native conversation that continues on the same account.
    pub session_id: Option<String>,
    /// When the client said the limit renews (unix ms), if it said.
    pub resets_at: Option<i64>,
    /// Next automatic check (unix ms).
    pub next_check_at: i64,
    /// Automatic resumes tried that hit the limit again.
    pub checks: u32,
    pub message: String,
    pub paused_at: i64,
    pub resumed_at: Option<i64>,
    pub resumed_by: Option<String>,
    /// `same_account`, `account:<label>` or `api_key`.
    pub resumed_with: Option<String>,
}

/// Account of the service for the next run: subscription (default) or the user's API key.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiReserve {
    /// Used only when the user turned it on.
    pub enabled: bool,
    /// Encrypted with the app key (`utils::crypto`); never returned by the API.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key_enc: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaPolicy {
    /// Without a known renewal time, minutes until the first automatic check (doubles up to 6 h).
    pub recheck_minutes: u64,
    /// Paid API key reserve per service (`claude`, `codex`).
    #[serde(default)]
    pub api_reserve: BTreeMap<String, ApiReserve>,
}

impl Default for QuotaPolicy {
    fn default() -> Self {
        Self {
            recheck_minutes: 30,
            api_reserve: BTreeMap::new(),
        }
    }
}

/// Something the user may want on their phone ("quota_paused", "quota_resumed").
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub seq: u64,
    pub kind: String,
    pub task_id: String,
    pub title: String,
    pub service: String,
    pub account: String,
    pub resets_at: Option<i64>,
    pub message: String,
    pub at: i64,
}

/// Winner of a comparison: always a task *and* the SHA that was verified and approved.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Winner {
    pub task_id: String,
    pub candidate_label: String,
    pub sha: String,
    pub decision_id: String,
    pub actor: String,
    pub note: String,
    pub at: i64,
}

/// "Comparar agentes": the same brief sent to 2–4 candidates. Each candidate is an ordinary
/// task (own worktree, branch, delivery and clean-checkout verification). The comparison only
/// groups them and records which verified SHA won.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub brief: String,
    pub task_ids: Vec<String>,
    pub winner: Option<Winner>,
    pub created_by: String,
    pub created_at: i64,
}

/// ask_user card: an agent needs a decision from the user before it can go on.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub id: String,
    /// Who asked: role label inside a team ("Revisor") or "Implementador".
    pub asked_by: String,
    /// Team role index that asked (0 = implementer).
    pub role_index: usize,
    /// SHA under review when a reviewer asked; None while the implementer works.
    pub sha: Option<String>,
    pub attempt: u32,
    pub question: String,
    pub options: Vec<String>,
    /// Stage resumed after the answer (`running` or `team_review`).
    pub resume: Stage,
    pub asked_at: i64,
    pub answer: Option<String>,
    pub answered_by: Option<String>,
    pub answered_at: Option<i64>,
}

/// One role of a team. Index 0 is always the implementer; the others review the verified SHA.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamRole {
    /// `dev`, `reviewer` or `qa`.
    pub role: String,
    pub label: String,
    /// Normalized executor: `test:<command>`, `native:<service>:<model>` or `external` (dev only).
    pub executor: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoleRunStatus {
    Running,
    Approved,
    RequestedChanges,
    AskedUser,
    /// The role could not give a trustworthy verdict (crash, edits, missing verdict, restart).
    Error,
    /// A new delivery arrived while the role was running; its verdict no longer applies.
    Superseded,
    /// The role's account ran out of quota; the same role runs again on the same SHA.
    QuotaPaused,
}

/// One pass of a reviewer/QA role over one verified SHA.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleRun {
    pub id: String,
    pub role_index: usize,
    pub label: String,
    pub sha: String,
    pub attempt: u32,
    pub status: RoleRunStatus,
    pub notes: String,
    pub log_ref: String,
    pub started_at: i64,
    pub finished_at: Option<i64>,
}

/// "Equipes": one task handed from the implementer to reviewer/QA agents. Every role works on
/// the same verified SHA; a request for changes hands the work back to the implementer.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Team {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub brief: String,
    pub task_id: String,
    pub roles: Vec<TeamRole>,
    pub runs: Vec<RoleRun>,
    /// Requested changes start the implementer's next attempt without waiting for a click.
    pub auto_handoff: bool,
    pub created_by: String,
    pub created_at: i64,
}

/// One part of a split, planned by the planner agent (or given by the user).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SplitPart {
    pub title: String,
    pub brief: String,
    /// Normalized executor of the agent that does this part.
    pub executor: String,
    pub task_id: Option<String>,
}

/// "Dividir": a planner splits one request into parts; each part is an ordinary task (own
/// worktree, delivery and clean-checkout verification). When every part is verified, the
/// delivered SHAs are merged in order into an integration task, which is verified again and
/// approved by the user like any other task (decision bound to the tested SHA).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Split {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub brief: String,
    /// `native:<service>:<model>`, `test:<command>` or `manual` (parts given by the user).
    pub planner: String,
    pub workers: Vec<String>,
    pub max_parts: usize,
    /// `planning`, `planned` or `error`.
    pub plan_status: String,
    pub plan_note: String,
    pub parts: Vec<SplitPart>,
    /// Every integration attempt, newest last.
    pub integration_task_ids: Vec<String>,
    /// Part SHAs used by the latest integration attempt (avoids merging the same set twice).
    pub merged_shas: Vec<String>,
    pub merge_note: String,
    pub auto_integrate: bool,
    pub created_by: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub seq: u64,
    pub task_id: String,
    pub from: Option<Stage>,
    pub to: Stage,
    pub reason: String,
    pub actor: String,
    pub idempotency_key: Option<String>,
    pub at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub schema_version: u32,
    pub projects: Vec<Project>,
    pub tasks: Vec<Task>,
    #[serde(default)]
    pub comparisons: Vec<Comparison>,
    #[serde(default)]
    pub teams: Vec<Team>,
    #[serde(default)]
    pub splits: Vec<Split>,
    pub events: Vec<Event>,
    pub next_seq: u64,
    /// Idempotency key -> recorded response of the first call.
    pub idempotency: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub quota_policy: QuotaPolicy,
    /// Latest notices (bounded), also delivered to the notice hook.
    #[serde(default)]
    pub notices: Vec<Notice>,
}
