//! Persistência da Central: `central/state.json` (conexões e projetos) e
//! `central/conversations/<id>.json` (uma conversa por arquivo), dentro do
//! diretório de dados do app. Tokens nunca vão em texto puro: são cifrados
//! com `utils::crypto::encrypt_string` (AES-256-GCM, mesma chave das contas).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tokio::sync::Mutex;

/// Serializa leitura-modificação-escrita do estado e das conversas.
pub static STORE_LOCK: Mutex<()> = Mutex::const_new(());

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CentralState {
    #[serde(default)]
    pub github: Option<GithubConnection>,
    /// Client ID de um OAuth App do próprio usuário (com "Device flow" ativado).
    #[serde(default)]
    pub github_client_id: Option<String>,
    #[serde(default)]
    pub projects: Vec<Project>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GithubConnection {
    pub login: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub scopes: Vec<String>,
    /// `device_flow`, `gh_cli` ou `token`.
    pub source: String,
    /// Token cifrado (prefixo de versão do `utils::crypto`).
    pub token_enc: String,
    pub connected_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub github_repo: Option<String>,
    pub added_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Usage {
    #[serde(default)]
    pub prompt_tokens: u64,
    #[serde(default)]
    pub completion_tokens: u64,
    #[serde(default)]
    pub total_tokens: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    /// `user`, `assistant` ou `error`.
    pub role: String,
    pub content: String,
    pub at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub project_id: Option<String>,
    pub model: String,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub messages: Vec<ChatMessage>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConversationSummary {
    pub id: String,
    pub title: String,
    pub project_id: Option<String>,
    pub model: String,
    pub updated_at: i64,
    pub message_count: usize,
    pub total_tokens: u64,
    pub last_message: Option<String>,
}

impl Conversation {
    pub fn total_tokens(&self) -> u64 {
        self.messages
            .iter()
            .filter_map(|m| m.usage.as_ref())
            .map(|u| u.total_tokens)
            .sum()
    }

    pub fn summary(&self) -> ConversationSummary {
        ConversationSummary {
            id: self.id.clone(),
            title: self.title.clone(),
            project_id: self.project_id.clone(),
            model: self.model.clone(),
            updated_at: self.updated_at,
            message_count: self.messages.len(),
            total_tokens: self.total_tokens(),
            last_message: self
                .messages
                .last()
                .map(|m| m.content.chars().take(140).collect()),
        }
    }
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn base_dir() -> Result<PathBuf, String> {
    let dir = crate::modules::account::get_data_dir()?.join("central");
    std::fs::create_dir_all(dir.join("conversations"))
        .map_err(|e| format!("Não foi possível criar a pasta da Central: {}", e))?;
    Ok(dir)
}

pub fn load_state(dir: &Path) -> Result<CentralState, String> {
    let path = dir.join("state.json");
    if !path.exists() {
        return Ok(CentralState::default());
    }
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("Falha ao ler {}: {}", path.display(), e))?;
    serde_json::from_str(&raw).map_err(|e| format!("state.json inválido: {}", e))
}

pub fn save_state(dir: &Path, state: &CentralState) -> Result<(), String> {
    write_json_atomic(&dir.join("state.json"), state)
}

/// IDs são gerados por nós (UUID), mas validamos para nunca sair da pasta.
fn conversation_path(dir: &Path, id: &str) -> Result<PathBuf, String> {
    if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err("ID de conversa inválido.".to_string());
    }
    Ok(dir.join("conversations").join(format!("{}.json", id)))
}

pub fn load_conversation(dir: &Path, id: &str) -> Result<Conversation, String> {
    let path = conversation_path(dir, id)?;
    let raw = std::fs::read_to_string(&path).map_err(|_| "Conversa não encontrada.".to_string())?;
    serde_json::from_str(&raw).map_err(|e| format!("Conversa corrompida: {}", e))
}

pub fn save_conversation(dir: &Path, conv: &Conversation) -> Result<(), String> {
    write_json_atomic(&conversation_path(dir, &conv.id)?, conv)
}

pub fn delete_conversation(dir: &Path, id: &str) -> Result<(), String> {
    let path = conversation_path(dir, id)?;
    if path.exists() {
        std::fs::remove_file(&path).map_err(|e| format!("Falha ao apagar a conversa: {}", e))?;
    }
    Ok(())
}

pub fn list_conversations(dir: &Path) -> Vec<ConversationSummary> {
    let mut out: Vec<ConversationSummary> = std::fs::read_dir(dir.join("conversations"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().map(|x| x == "json").unwrap_or(false))
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .filter_map(|raw| serde_json::from_str::<Conversation>(&raw).ok())
        .map(|c| c.summary())
        .collect();
    out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    out
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let data = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, data).map_err(|e| format!("Falha ao gravar {}: {}", tmp.display(), e))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("Falha ao gravar {}: {}", path.display(), e))
}
