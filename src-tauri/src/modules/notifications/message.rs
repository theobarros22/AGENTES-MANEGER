//! O que vai para o celular: só status. Nada de código, diff, log ou segredo.
//!
//! Cada aviso é montado aqui a partir de campos curtos (projeto, tarefa, tipo de evento e,
//! no máximo, a pergunta do agente). O motivo bruto da transição **não** é usado, porque pode
//! trazer o fim da saída do executor. Todo texto livre passa por `clean()`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    /// O agente terminou e entregou; a verificação começou.
    TaskDone,
    /// A verificação no checkout limpo falhou (volta para correção ou bloqueia).
    VerifyFailed,
    /// Um agente abriu um cartão de pergunta e espera a resposta.
    WaitingUser,
    /// A assinatura do agente atingiu o limite de uso; a tarefa parou.
    Quota,
    /// Verificação (e revisão da equipe, se houver) passou: falta a sua aprovação.
    ReadyForApproval,
    /// O agente falhou ou a tarefa ficou bloqueada (tentativas esgotadas).
    AgentFailed,
    /// Mensagem do botão "Enviar teste".
    Test,
}

impl EventKind {
    pub const CONFIGURABLE: [EventKind; 6] = [
        EventKind::ReadyForApproval,
        EventKind::WaitingUser,
        EventKind::VerifyFailed,
        EventKind::Quota,
        EventKind::AgentFailed,
        EventKind::TaskDone,
    ];

    pub fn key(self) -> &'static str {
        match self {
            EventKind::TaskDone => "task_done",
            EventKind::VerifyFailed => "verify_failed",
            EventKind::WaitingUser => "waiting_user",
            EventKind::Quota => "quota",
            EventKind::ReadyForApproval => "ready_for_approval",
            EventKind::AgentFailed => "agent_failed",
            EventKind::Test => "test",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::CONFIGURABLE
            .iter()
            .copied()
            .chain(std::iter::once(EventKind::Test))
            .find(|k| k.key() == key)
    }

    pub fn title(self) -> &'static str {
        match self {
            EventKind::TaskDone => "Agente terminou",
            EventKind::VerifyFailed => "Verificação falhou",
            EventKind::WaitingUser => "Agente esperando sua resposta",
            EventKind::Quota => "Parou por limite de uso",
            EventKind::ReadyForApproval => "Pronto para aprovar",
            EventKind::AgentFailed => "Agente parou com erro",
            EventKind::Test => "Teste do AGENTES MANEGER",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            EventKind::TaskDone => "🏁",
            EventKind::VerifyFailed => "❌",
            EventKind::WaitingUser => "❓",
            EventKind::Quota => "⏸️",
            EventKind::ReadyForApproval => "✅",
            EventKind::AgentFailed => "⚠️",
            EventKind::Test => "🔔",
        }
    }

    /// Tags do ntfy (viram emoji no app do celular).
    pub fn ntfy_tags(self) -> &'static str {
        match self {
            EventKind::TaskDone => "checkered_flag",
            EventKind::VerifyFailed => "x",
            EventKind::WaitingUser => "question",
            EventKind::Quota => "pause_button",
            EventKind::ReadyForApproval => "white_check_mark",
            EventKind::AgentFailed => "warning",
            EventKind::Test => "bell",
        }
    }

    /// Prioridade do ntfy: o que pede ação sua toca mais alto.
    pub fn ntfy_priority(self) -> u8 {
        match self {
            EventKind::WaitingUser | EventKind::ReadyForApproval => 4,
            EventKind::VerifyFailed | EventKind::Quota | EventKind::AgentFailed => 3,
            EventKind::TaskDone | EventKind::Test => 2,
        }
    }

    /// Eventos ligados por padrão: todos, menos "agente terminou" (vem logo antes de
    /// "pronto para aprovar" ou "verificação falhou").
    pub fn default_on(self) -> bool {
        !matches!(self, EventKind::TaskDone)
    }
}

/// Um aviso já reduzido ao que pode sair do computador.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub kind: EventKind,
    pub project: String,
    pub task: String,
    /// Chave de deduplicação (tarefa + tentativa + tipo).
    pub dedupe_key: String,
    /// Linha curta de status, já escrita por este módulo ou limpa por `clean()`.
    pub detail: String,
}

/// Título e corpo prontos para qualquer canal (texto simples, sem Markdown).
pub struct Rendered {
    pub title: String,
    pub body: String,
}

impl Notice {
    pub fn render(&self) -> Rendered {
        let title = format!("{} {}", self.kind.icon(), self.kind.title());
        let mut lines = Vec::new();
        if !self.project.is_empty() {
            lines.push(format!("Projeto: {}", self.project));
        }
        if !self.task.is_empty() {
            lines.push(format!("Tarefa: {}", self.task));
        }
        if !self.detail.is_empty() {
            lines.push(self.detail.clone());
        }
        Rendered {
            title,
            body: lines.join("\n"),
        }
    }

    pub fn test() -> Self {
        Notice {
            kind: EventKind::Test,
            project: String::new(),
            task: String::new(),
            dedupe_key: String::new(),
            detail: "Se você recebeu isto, o celular está conectado. Os avisos trazem só o status das tarefas, nunca código.".into(),
        }
    }
}

/// Reduz texto livre (título da tarefa, pergunta do agente) a uma linha segura:
/// tira blocos de código, junta espaços, esconde o que parece token e corta no limite.
pub fn clean(text: &str, max_chars: usize) -> String {
    // Blocos ``` ... ``` e trechos `inline` somem por inteiro.
    let mut out = String::new();
    let mut in_block = false;
    for (i, part) in text.split("```").enumerate() {
        if i > 0 {
            in_block = !in_block;
        }
        if !in_block {
            out.push_str(part);
            out.push(' ');
        } else {
            out.push_str(" [código omitido] ");
        }
    }
    let mut no_inline = String::new();
    let mut in_tick = false;
    for c in out.chars() {
        if c == '`' {
            in_tick = !in_tick;
            if in_tick {
                no_inline.push('…');
            }
            continue;
        }
        if !in_tick {
            no_inline.push(c);
        }
    }
    let words: Vec<String> = no_inline
        .split_whitespace()
        .map(|w| {
            if looks_secret(w) {
                "[oculto]".to_string()
            } else {
                w.to_string()
            }
        })
        .collect();
    let joined = words.join(" ");
    truncate(&joined, max_chars)
}

fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut s: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    s.push('…');
    s
}

/// Heurística conservadora: prefixos de tokens conhecidos ou sequência longa sem espaço com
/// letras e dígitos misturados (chaves, hashes completos, base64).
pub fn looks_secret(word: &str) -> bool {
    let w = word.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    const PREFIXES: [&str; 10] = [
        "sk-",
        "ghp_",
        "gho_",
        "ghs_",
        "ghu_",
        "github_pat_",
        "xox",
        "AKIA",
        "AIza",
        "ya29.",
    ];
    if PREFIXES.iter().any(|p| w.starts_with(p)) && w.len() > 12 {
        return true;
    }
    // Token de bot do Telegram: 123456789:AA…
    if let Some((id, rest)) = w.split_once(':') {
        if id.len() >= 6 && id.chars().all(|c| c.is_ascii_digit()) && rest.len() >= 30 {
            return true;
        }
    }
    if w.len() >= 32 {
        let has_digit = w.chars().any(|c| c.is_ascii_digit());
        let has_alpha = w.chars().any(|c| c.is_ascii_alphabetic());
        let compact = w
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '/' | '=' | '.'));
        if has_digit && has_alpha && compact {
            return true;
        }
    }
    false
}

/// Remove do texto de erro qualquer ocorrência dos segredos informados (a URL do Telegram
/// leva o token do bot; erros do reqwest repetem a URL).
pub fn redact(text: &str, secrets: &[&str]) -> String {
    let mut out = text.to_string();
    for s in secrets.iter().filter(|s| s.len() >= 4) {
        out = out.replace(s, "[oculto]");
    }
    out
}
