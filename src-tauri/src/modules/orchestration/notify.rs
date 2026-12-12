//! Ponte entre as transições da orquestração e os avisos no celular
//! (`modules::notifications`). Só monta status curto a partir de campos conhecidos; o motivo
//! bruto da transição não sai daqui, porque pode trazer a saída do executor.

use super::model::{Stage, State};
use super::native::QUOTA_MARK;
use crate::modules::notifications::message::{clean, EventKind, Notice};

/// Decide se a transição vira aviso e qual. Pura: testável sem rede.
pub(super) fn notice_for(
    state: &State,
    idx: usize,
    from: Stage,
    to: Stage,
    reason: &str,
) -> Option<Notice> {
    let task = state.tasks.get(idx)?;
    let project = state.projects.iter().find(|p| p.id == task.project_id);
    let max = project.map(|p| p.max_attempts).unwrap_or(0);
    let attempt = task.attempt;

    let (kind, detail) = if to == Stage::WaitingUser {
        let q = task.open_question()?;
        let mut d = format!(
            "{} perguntou: {}",
            clean(&q.asked_by, 40),
            clean(&q.question, 180)
        );
        let opts: Vec<String> = q.options.iter().take(4).map(|o| clean(o, 40)).collect();
        if !opts.is_empty() {
            d.push_str(&format!("\nOpções: {}", opts.join(" / ")));
        }
        d.push_str("\nResponda no app para o agente continuar.");
        (EventKind::WaitingUser, d)
    } else if from == to {
        return None;
    } else if to == Stage::QuotaPaused || reason.contains(QUOTA_MARK) {
        (
            EventKind::Quota,
            "A cota da conta do agente acabou e a tarefa foi pausada onde parou, sem gastar tentativa. Ela retoma sozinha quando a cota dessa conta renovar, ou toque em Retomar no app. Não foi passada para outra conta.".to_string(),
        )
    } else if from == Stage::QuotaPaused {
        (
            EventKind::Quota,
            format!("Tarefa retomada depois da pausa por cota (tentativa {attempt})."),
        )
    } else if to == Stage::InReview {
        let d = if from == Stage::TeamReview {
            "A equipe revisou e aprovou. Falta a sua aprovação no app."
        } else {
            "A verificação passou. Abra o app para revisar e aprovar."
        };
        (EventKind::ReadyForApproval, d.to_string())
    } else if from == Stage::Verifying && matches!(to, Stage::Fixing | Stage::Blocked) {
        let d = if to == Stage::Blocked {
            format!("Tentativa {attempt} de {max}: tentativas esgotadas, tarefa bloqueada.")
        } else {
            format!("Tentativa {attempt} de {max}: volta para correção.")
        };
        (EventKind::VerifyFailed, d)
    } else if from == Stage::Running && to == Stage::Verifying {
        (
            EventKind::TaskDone,
            format!("Entregou o trabalho (tentativa {attempt}); verificação em andamento."),
        )
    } else if to == Stage::Blocked {
        (
            EventKind::AgentFailed,
            "A tarefa ficou bloqueada. Abra o app para ver o motivo.".to_string(),
        )
    } else if from == Stage::Running && to == Stage::Fixing {
        (
            EventKind::AgentFailed,
            format!("Tentativa {attempt} de {max} falhou; volta para correção."),
        )
    } else {
        return None;
    };

    let mut title = clean(&task.title, 80);
    if !task.candidate_label.is_empty() {
        title.push_str(&format!(" ({})", clean(&task.candidate_label, 20)));
    }
    Some(Notice {
        kind,
        project: project.map(|p| clean(&p.name, 60)).unwrap_or_default(),
        task: title,
        dedupe_key: format!(
            "{}:{}:{}:{}",
            task.id,
            attempt,
            kind.key(),
            task.questions.len()
        ),
        detail,
    })
}

pub(super) fn on_transition(state: &State, idx: usize, from: Stage, to: Stage, reason: &str) {
    if let Some(n) = notice_for(state, idx, from, to, reason) {
        crate::modules::notifications::emit(n);
    }
}
