//! Configuração dos avisos: `notifications/config.json` no diretório de dados do app.
//!
//! Token do bot do Telegram, tópico e token do ntfy são cifrados com
//! `utils::crypto::encrypt_string` (AES-256-GCM, mesma chave das contas e do GitHub).
//! O tópico do ntfy também é segredo: quem souber o nome lê as mensagens.
//!
//! Headless/CLI: as variáveis `ABV_TELEGRAM_BOT_TOKEN`, `ABV_TELEGRAM_CHAT_ID`,
//! `ABV_NTFY_SERVER`, `ABV_NTFY_TOPIC`, `ABV_NTFY_TOKEN` e `ABV_NOTIFY_EVENTS`
//! (lista separada por vírgula) completam ou substituem o arquivo.
//! `ABV_TELEGRAM_API_BASE` troca o endereço da API do Telegram (servidor próprio ou testes).

use super::message::EventKind;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub const DEFAULT_NTFY_SERVER: &str = "https://ntfy.sh";
pub const DEFAULT_TELEGRAM_API: &str = "https://api.telegram.org";
const HISTORY_MAX: usize = 30;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NotifyConfig {
    /// Chave geral: desligada, nada sai do computador.
    #[serde(default)]
    pub enabled: bool,
    /// Evento → ligado. Ausente = padrão de `EventKind::default_on`.
    #[serde(default)]
    pub events: BTreeMap<String, bool>,
    #[serde(default)]
    pub telegram: Option<TelegramConfig>,
    #[serde(default)]
    pub ntfy: Option<NtfyConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelegramConfig {
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Token do bot, cifrado.
    pub bot_token_enc: String,
    /// Conversa de destino (número; negativo para grupos).
    #[serde(default)]
    pub chat_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NtfyConfig {
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default = "default_server")]
    pub server: String,
    /// Nome do tópico, cifrado.
    pub topic_enc: String,
    /// Token de acesso (servidor próprio ou tópico reservado), cifrado.
    #[serde(default)]
    pub access_token_enc: Option<String>,
}

fn yes() -> bool {
    true
}

fn default_server() -> String {
    DEFAULT_NTFY_SERVER.to_string()
}

/// Uma entrega registrada (sem o texto enviado).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub at: i64,
    pub kind: String,
    pub title: String,
    pub project: String,
    pub channel: String,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Canais já decifrados, prontos para enviar. Nunca serializado.
#[derive(Clone)]
pub struct Resolved {
    pub enabled: bool,
    pub events: BTreeMap<String, bool>,
    pub telegram: Option<TelegramTarget>,
    pub ntfy: Option<NtfyTarget>,
}

#[derive(Clone)]
pub struct TelegramTarget {
    pub api_base: String,
    pub token: String,
    pub chat_id: String,
}

#[derive(Clone)]
pub struct NtfyTarget {
    pub server: String,
    pub topic: String,
    pub access_token: Option<String>,
}

impl Resolved {
    pub fn wants(&self, kind: EventKind) -> bool {
        if kind == EventKind::Test {
            return true;
        }
        self.enabled
            && self
                .events
                .get(kind.key())
                .copied()
                .unwrap_or_else(|| kind.default_on())
    }
}

pub fn dir() -> Result<PathBuf, String> {
    let dir = match std::env::var_os("ABV_NOTIFICATIONS_DIR").filter(|v| !v.is_empty()) {
        Some(d) => PathBuf::from(d),
        None => crate::modules::account::get_data_dir()?.join("notifications"),
    };
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Não foi possível criar a pasta de avisos: {e}"))?;
    Ok(dir)
}

pub fn load() -> Result<NotifyConfig, String> {
    let path = dir()?.join("config.json");
    match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|e| format!("Configuração de avisos ilegível: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(NotifyConfig::default()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn save(cfg: &NotifyConfig) -> Result<(), String> {
    let dir = dir()?;
    let tmp = dir.join("config.json.tmp");
    let bytes = serde_json::to_vec_pretty(cfg).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join("config.json")).map_err(|e| e.to_string())
}

fn env(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Lê o arquivo, aplica as variáveis de ambiente e decifra os segredos.
pub fn resolve(cfg: &NotifyConfig) -> Result<Resolved, String> {
    let decrypt = crate::utils::crypto::decrypt_string;
    let mut events = cfg.events.clone();
    if let Some(list) = env("ABV_NOTIFY_EVENTS") {
        events.clear();
        for k in EventKind::CONFIGURABLE {
            events.insert(k.key().to_string(), false);
        }
        for key in list.split(',').map(str::trim) {
            if EventKind::from_key(key).is_some() {
                events.insert(key.to_string(), true);
            }
        }
    }

    let api_base = env("ABV_TELEGRAM_API_BASE").unwrap_or_else(|| DEFAULT_TELEGRAM_API.into());
    let telegram = match (env("ABV_TELEGRAM_BOT_TOKEN"), &cfg.telegram) {
        (Some(token), file) => Some(TelegramTarget {
            api_base,
            token,
            chat_id: env("ABV_TELEGRAM_CHAT_ID")
                .or_else(|| file.as_ref().map(|t| t.chat_id.clone()))
                .unwrap_or_default(),
        }),
        (None, Some(t)) if t.enabled => Some(TelegramTarget {
            api_base,
            token: decrypt(&t.bot_token_enc)?,
            chat_id: env("ABV_TELEGRAM_CHAT_ID").unwrap_or_else(|| t.chat_id.clone()),
        }),
        _ => None,
    };

    let ntfy = match (env("ABV_NTFY_TOPIC"), &cfg.ntfy) {
        (Some(topic), file) => Some(NtfyTarget {
            server: env("ABV_NTFY_SERVER")
                .or_else(|| file.as_ref().map(|n| n.server.clone()))
                .unwrap_or_else(default_server),
            topic,
            access_token: env("ABV_NTFY_TOKEN"),
        }),
        (None, Some(n)) if n.enabled => Some(NtfyTarget {
            server: env("ABV_NTFY_SERVER").unwrap_or_else(|| n.server.clone()),
            topic: decrypt(&n.topic_enc)?,
            access_token: match (env("ABV_NTFY_TOKEN"), &n.access_token_enc) {
                (Some(t), _) => Some(t),
                (None, Some(enc)) => Some(decrypt(enc)?),
                (None, None) => None,
            },
        }),
        _ => None,
    };

    let env_enabled = env("ABV_TELEGRAM_BOT_TOKEN").is_some() || env("ABV_NTFY_TOPIC").is_some();
    Ok(Resolved {
        enabled: cfg.enabled || env_enabled,
        events,
        telegram,
        ntfy,
    })
}

pub fn load_history() -> Vec<HistoryEntry> {
    dir()
        .ok()
        .and_then(|d| std::fs::read(d.join("history.json")).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn push_history(entries: Vec<HistoryEntry>) {
    if entries.is_empty() {
        return;
    }
    let Ok(dir) = dir() else { return };
    let mut all = load_history();
    all.extend(entries);
    let excess = all.len().saturating_sub(HISTORY_MAX);
    all.drain(..excess);
    if let Ok(bytes) = serde_json::to_vec_pretty(&all) {
        let tmp = dir.join("history.json.tmp");
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, dir.join("history.json"));
        }
    }
}

// ---------- validação ----------

pub fn valid_bot_token(token: &str) -> bool {
    let Some((id, secret)) = token.split_once(':') else {
        return false;
    };
    !id.is_empty()
        && id.len() <= 20
        && id.chars().all(|c| c.is_ascii_digit())
        && (30..=100).contains(&secret.len())
        && secret
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub fn valid_chat_id(id: &str) -> bool {
    let digits = id.strip_prefix('-').unwrap_or(id);
    (!digits.is_empty() && digits.len() <= 20 && digits.chars().all(|c| c.is_ascii_digit()))
        || (id.starts_with('@')
            && id.len() > 5
            && id[1..]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

pub fn valid_topic(topic: &str) -> bool {
    (1..=64).contains(&topic.len())
        && topic
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub fn valid_server(server: &str) -> bool {
    url::Url::parse(server)
        .map(|u| matches!(u.scheme(), "https" | "http") && u.host_str().is_some())
        .unwrap_or(false)
}

/// Mostra só o fim de um segredo, para a pessoa reconhecer qual está salvo.
pub fn hint(secret: &str) -> String {
    let tail: String = secret
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("…{tail}")
}
