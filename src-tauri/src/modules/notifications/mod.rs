//! Avisos no celular: status da orquestração/Central enviados por Telegram (bot próprio) e/ou
//! ntfy. Só status curto (projeto, tarefa, o que aconteceu); nunca código, diff, log ou segredo.
//!
//! Contrato por ação, igual ao da Central: `{ "action": "...", ...campos }` → JSON.
//! Usado pelo comando Tauri `notifications_command` e pela rota `POST /api/notifications`.
//!
//! Quem gera eventos chama `emit(notice)`: não bloqueia, não falha. A entrega acontece numa
//! thread própria, com fila limitada, deduplicação e limite por minuto.

pub mod channels;
pub mod config;
pub mod message;

#[cfg(test)]
mod tests;

use channels::Telegram;
use config::{HistoryEntry, NotifyConfig, NtfyConfig, Resolved, TelegramConfig};
use message::{EventKind, Notice};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const QUEUE_SIZE: usize = 64;
const MAX_PER_MINUTE: usize = 20;
const DEDUPE_WINDOW: Duration = Duration::from_secs(10 * 60);

#[cfg_attr(test, allow(dead_code))]
static QUEUE: OnceLock<SyncSender<Notice>> = OnceLock::new();
/// Serializa leitura-modificação-escrita do arquivo de configuração.
static CONFIG_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
pub(crate) static TEST_SINK: Mutex<Vec<Notice>> = Mutex::new(Vec::new());

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Entrega assíncrona de um aviso. Nunca bloqueia quem chama (pode estar segurando locks da
/// orquestração): se a fila estiver cheia, o aviso é descartado e registrado no log.
pub fn emit(notice: Notice) {
    #[cfg(test)]
    {
        TEST_SINK
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(notice);
    }
    #[cfg(not(test))]
    {
        let tx = QUEUE.get_or_init(start_worker);
        if let Err(std::sync::mpsc::TrySendError::Full(n)) = tx.try_send(notice) {
            tracing::warn!("Fila de avisos cheia; aviso '{}' descartado", n.kind.key());
        }
    }
}

#[cfg_attr(test, allow(dead_code))]
fn start_worker() -> SyncSender<Notice> {
    let (tx, rx) = sync_channel::<Notice>(QUEUE_SIZE);
    let spawned = std::thread::Builder::new()
        .name("notifications".into())
        .spawn(move || {
            let mut gate = Gate::default();
            while let Ok(notice) = rx.recv() {
                deliver_one(&mut gate, notice);
            }
        });
    if let Err(e) = spawned {
        tracing::warn!("Não foi possível iniciar a thread de avisos: {e}");
    }
    tx
}

/// Deduplicação (mesma tarefa/tentativa/evento) e limite por minuto.
#[derive(Default)]
pub(crate) struct Gate {
    seen: HashMap<String, Instant>,
    recent: Vec<Instant>,
}

impl Gate {
    pub(crate) fn admit(&mut self, notice: &Notice, now: Instant) -> bool {
        self.seen
            .retain(|_, at| now.duration_since(*at) < DEDUPE_WINDOW);
        self.recent
            .retain(|at| now.duration_since(*at) < Duration::from_secs(60));
        if !notice.dedupe_key.is_empty() && self.seen.contains_key(&notice.dedupe_key) {
            return false;
        }
        if self.recent.len() >= MAX_PER_MINUTE {
            return false;
        }
        if !notice.dedupe_key.is_empty() {
            self.seen.insert(notice.dedupe_key.clone(), now);
        }
        self.recent.push(now);
        true
    }
}

#[cfg_attr(test, allow(dead_code))]
fn deliver_one(gate: &mut Gate, notice: Notice) {
    let resolved = match config::load().and_then(|c| config::resolve(&c)) {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!("Avisos: configuração indisponível: {e}");
            return;
        }
    };
    if !resolved.wants(notice.kind) || !gate.admit(&notice, Instant::now()) {
        return;
    }
    let results = send_all(&resolved, &notice, None);
    config::push_history(results);
}

/// Envia para os canais ativos (ou só para `only`) e devolve o registro de cada entrega.
fn send_all(cfg: &Resolved, notice: &Notice, only: Option<&str>) -> Vec<HistoryEntry> {
    let chans: Vec<_> = channels::active(cfg)
        .into_iter()
        .filter(|c| only.is_none_or(|o| o == c.id()))
        .collect();
    if chans.is_empty() {
        return Vec::new();
    }
    let client = channels::client();
    chans
        .iter()
        .map(|ch| {
            let outcome = client
                .as_ref()
                .map_err(|e| e.clone())
                .and_then(|c| ch.send(c, notice));
            if let Err(e) = &outcome {
                tracing::warn!("Aviso por {} falhou: {e}", ch.id());
            }
            HistoryEntry {
                at: now_ms(),
                kind: notice.kind.key().to_string(),
                title: notice.kind.title().to_string(),
                project: notice.project.clone(),
                channel: ch.id().to_string(),
                ok: outcome.is_ok(),
                error: outcome.err(),
            }
        })
        .collect()
}

// ---------- contrato por ação ----------

fn str_field<'a>(payload: &'a Value, key: &str) -> Option<&'a str> {
    payload
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn env_set(key: &str) -> bool {
    std::env::var(key)
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
}

fn view(cfg: &NotifyConfig) -> Value {
    let decrypt = |s: &str| crate::utils::crypto::decrypt_string(s).ok();
    let events: Vec<Value> = EventKind::CONFIGURABLE
        .iter()
        .map(|k| {
            json!({
                "key": k.key(),
                "title": k.title(),
                "enabled": cfg.events.get(k.key()).copied().unwrap_or_else(|| k.default_on()),
            })
        })
        .collect();
    let telegram = cfg.telegram.as_ref().map(|t| {
        json!({
            "enabled": t.enabled,
            "chat_id": t.chat_id,
            "token_hint": decrypt(&t.bot_token_enc).map(|s| config::hint(&s)),
        })
    });
    let ntfy = cfg.ntfy.as_ref().map(|n| {
        json!({
            "enabled": n.enabled,
            "server": n.server,
            "topic_hint": decrypt(&n.topic_enc).map(|s| config::hint(&s)),
            "has_access_token": n.access_token_enc.is_some(),
        })
    });
    let mut history = config::load_history();
    history.reverse();
    history.truncate(10);
    json!({
        "enabled": cfg.enabled,
        "events": events,
        "telegram": telegram,
        "ntfy": ntfy,
        "env_override": {
            "telegram": env_set("ABV_TELEGRAM_BOT_TOKEN"),
            "ntfy": env_set("ABV_NTFY_TOPIC"),
            "events": env_set("ABV_NOTIFY_EVENTS"),
        },
        "history": history,
    })
}

fn encrypt(s: &str) -> Result<String, String> {
    crate::utils::crypto::encrypt_string(s)
}

/// Aplica uma alteração parcial. Campos ausentes ficam como estão; segredo vazio = manter.
fn apply_save(cfg: &mut NotifyConfig, p: &Value) -> Result<(), String> {
    if let Some(on) = p.get("enabled").and_then(Value::as_bool) {
        cfg.enabled = on;
    }
    if let Some(events) = p.get("events").and_then(Value::as_object) {
        for (key, on) in events {
            let kind = EventKind::from_key(key)
                .filter(|k| *k != EventKind::Test)
                .ok_or_else(|| format!("Evento desconhecido: {key}"))?;
            if let Some(on) = on.as_bool() {
                cfg.events.insert(kind.key().to_string(), on);
            }
        }
    }

    if let Some(t) = p.get("telegram").filter(|v| v.is_object()) {
        if t.get("remove").and_then(Value::as_bool) == Some(true) {
            cfg.telegram = None;
        } else {
            let token = str_field(t, "bot_token");
            if let Some(token) = token {
                if !config::valid_bot_token(token) {
                    return Err("Token do bot inválido. Ele tem o formato 123456789:AA… (copie da mensagem do @BotFather).".into());
                }
            }
            let chat_id = str_field(t, "chat_id");
            if let Some(id) = chat_id {
                if !config::valid_chat_id(id) {
                    return Err("Chat id inválido: use o número (ex.: 123456789) ou @canal.".into());
                }
            }
            let current = cfg.telegram.take();
            let bot_token_enc = match (token, current.as_ref()) {
                (Some(tk), _) => encrypt(tk)?,
                (None, Some(c)) => c.bot_token_enc.clone(),
                (None, None) => return Err("Informe o token do bot do Telegram.".into()),
            };
            cfg.telegram = Some(TelegramConfig {
                enabled: t
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .or(current.as_ref().map(|c| c.enabled))
                    .unwrap_or(true),
                bot_token_enc,
                chat_id: chat_id
                    .map(str::to_string)
                    .or(current.map(|c| c.chat_id))
                    .unwrap_or_default(),
            });
        }
    }

    if let Some(n) = p.get("ntfy").filter(|v| v.is_object()) {
        if n.get("remove").and_then(Value::as_bool) == Some(true) {
            cfg.ntfy = None;
        } else {
            let server = str_field(n, "server");
            if let Some(s) = server {
                if !config::valid_server(s) {
                    return Err("Servidor ntfy inválido: use um endereço http(s)://".into());
                }
            }
            let topic = str_field(n, "topic");
            if let Some(t) = topic {
                if !config::valid_topic(t) {
                    return Err("Tópico inválido: use só letras, números, - e _ (até 64).".into());
                }
            }
            let current = cfg.ntfy.take();
            let topic_enc = match (topic, current.as_ref()) {
                (Some(t), _) => encrypt(t)?,
                (None, Some(c)) => c.topic_enc.clone(),
                (None, None) => return Err("Informe o tópico do ntfy.".into()),
            };
            let access_token_enc =
                if n.get("clear_access_token").and_then(Value::as_bool) == Some(true) {
                    None
                } else {
                    match str_field(n, "access_token") {
                        Some(tok) => Some(encrypt(tok)?),
                        None => current.as_ref().and_then(|c| c.access_token_enc.clone()),
                    }
                };
            cfg.ntfy = Some(NtfyConfig {
                enabled: n
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .or(current.as_ref().map(|c| c.enabled))
                    .unwrap_or(true),
                server: server
                    .map(|s| s.trim_end_matches('/').to_string())
                    .or(current.map(|c| c.server))
                    .unwrap_or_else(|| config::DEFAULT_NTFY_SERVER.to_string()),
                topic_enc,
                access_token_enc,
            });
        }
    }
    Ok(())
}

fn dispatch(payload: Value) -> Result<Value, String> {
    let payload = payload.get("payload").cloned().unwrap_or(payload);
    let action = str_field(&payload, "action")
        .ok_or("Campo obrigatório ausente: action")?
        .to_string();
    match action.as_str() {
        "get" => Ok(view(&config::load()?)),
        "save" => {
            let _g = CONFIG_LOCK.lock().unwrap_or_else(|p| p.into_inner());
            let mut cfg = config::load()?;
            apply_save(&mut cfg, &payload)?;
            config::save(&cfg)?;
            Ok(view(&cfg))
        }
        "test" => {
            let cfg = config::load()?;
            let resolved = config::resolve(&cfg)?;
            let only = str_field(&payload, "channel");
            let results = send_all(&resolved, &Notice::test(), only);
            if results.is_empty() {
                return Err("Nenhum canal ligado. Configure o Telegram ou o ntfy primeiro.".into());
            }
            config::push_history(results.clone());
            Ok(json!({ "results": results, "config": view(&cfg) }))
        }
        "telegram_chats" => {
            // Token do campo (antes de salvar) ou o já salvo.
            let token = match str_field(&payload, "bot_token") {
                Some(t) => t.to_string(),
                None => {
                    let cfg = config::load()?;
                    let t = cfg.telegram.ok_or("Informe o token do bot primeiro.")?;
                    crate::utils::crypto::decrypt_string(&t.bot_token_enc)?
                }
            };
            if !config::valid_bot_token(&token) {
                return Err("Token do bot inválido.".into());
            }
            let tg = Telegram(config::TelegramTarget {
                api_base: std::env::var("ABV_TELEGRAM_API_BASE")
                    .ok()
                    .filter(|v| !v.trim().is_empty())
                    .unwrap_or_else(|| config::DEFAULT_TELEGRAM_API.into()),
                token,
                chat_id: String::new(),
            });
            let client = channels::client()?;
            let bot = tg.bot_name(&client)?;
            let chats = tg.recent_chats(&client)?;
            Ok(json!({ "bot": bot, "chats": chats }))
        }
        "history" => Ok(json!({ "history": config::load_history() })),
        other => Err(format!("Ação desconhecida: {other}")),
    }
}

/// Executa uma ação fora das threads do Tokio (as chamadas de rede são bloqueantes).
pub async fn execute(payload: Value) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || dispatch(payload))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn notifications_command(payload: Value) -> Result<Value, String> {
    execute(payload).await
}

/// Para os testes de canal: o envio de verdade, chamado de forma síncrona.
#[cfg(test)]
pub(crate) fn dispatch_sync(payload: Value) -> Result<Value, String> {
    dispatch(payload)
}

/// Para o canal genérico nos testes.
#[cfg(test)]
pub(crate) fn send_with(cfg: &Resolved, notice: &Notice) -> Vec<HistoryEntry> {
    send_all(cfg, notice, None)
}
