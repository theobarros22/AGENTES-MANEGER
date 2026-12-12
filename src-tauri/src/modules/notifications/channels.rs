//! Canais de entrega. Cada canal implementa `Channel`; para somar outro (Discord, e-mail,
//! WhatsApp Cloud API…) basta um novo tipo aqui e uma entrada em `config::Resolved`.
//!
//! Chamadas bloqueantes (reqwest::blocking): rodam na thread própria dos avisos ou em
//! `spawn_blocking`, nunca numa thread do Tokio.

use super::config::{NtfyTarget, Resolved, TelegramTarget};
use super::message::{redact, Notice};
use serde_json::{json, Value};
use std::time::Duration;

pub trait Channel {
    fn id(&self) -> &'static str;
    fn send(&self, client: &reqwest::blocking::Client, notice: &Notice) -> Result<(), String>;
}

pub fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .connect_timeout(Duration::from_secs(8))
        .user_agent("agentes-maneger-notifications")
        .build()
        .map_err(|e| e.to_string())
}

/// Canais ligados na configuração resolvida.
pub fn active(cfg: &Resolved) -> Vec<Box<dyn Channel + Send>> {
    let mut out: Vec<Box<dyn Channel + Send>> = Vec::new();
    if let Some(t) = &cfg.telegram {
        out.push(Box::new(Telegram(t.clone())));
    }
    if let Some(n) = &cfg.ntfy {
        out.push(Box::new(Ntfy(n.clone())));
    }
    out
}

pub struct Telegram(pub TelegramTarget);

impl Telegram {
    fn url(&self, method: &str) -> String {
        format!(
            "{}/bot{}/{}",
            self.0.api_base.trim_end_matches('/'),
            self.0.token,
            method
        )
    }

    fn err(&self, e: impl std::fmt::Display) -> String {
        redact(&e.to_string(), &[&self.0.token])
    }

    fn call(
        &self,
        client: &reqwest::blocking::Client,
        method: &str,
        body: Value,
    ) -> Result<Value, String> {
        let resp = client
            .post(self.url(method))
            .json(&body)
            .send()
            .map_err(|e| {
                self.err(format!(
                    "Telegram fora do ar ou bloqueado: {}",
                    e.without_url()
                ))
            })?;
        let status = resp.status();
        let v: Value = resp.json().unwrap_or(Value::Null);
        if v.get("ok").and_then(Value::as_bool) == Some(true) {
            return Ok(v);
        }
        let desc = v
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("resposta inesperada");
        let hint = match status.as_u16() {
            401 | 404 => " (confira o token do bot)",
            400 if desc.contains("chat not found") => {
                " (mande /start para o bot no celular e confira o chat id)"
            }
            403 => " (você bloqueou o bot ou ainda não mandou /start para ele)",
            _ => "",
        };
        Err(self.err(format!("Telegram {}: {desc}{hint}", status.as_u16())))
    }

    /// Conversas que mandaram mensagem ao bot recentemente (`getUpdates`), para achar o chat id.
    pub fn recent_chats(&self, client: &reqwest::blocking::Client) -> Result<Vec<Value>, String> {
        let v = self.call(client, "getUpdates", json!({ "limit": 50, "timeout": 0 }))?;
        let mut chats: Vec<Value> = Vec::new();
        for upd in v["result"].as_array().into_iter().flatten() {
            let msg = upd
                .get("message")
                .or_else(|| upd.get("channel_post"))
                .or_else(|| upd.get("my_chat_member"));
            let Some(chat) = msg.and_then(|m| m.get("chat")) else {
                continue;
            };
            let Some(id) = chat.get("id").and_then(Value::as_i64) else {
                continue;
            };
            if chats
                .iter()
                .any(|c| c["id"].as_str() == Some(id.to_string().as_str()))
            {
                continue;
            }
            let name = chat
                .get("title")
                .or_else(|| chat.get("first_name"))
                .and_then(Value::as_str)
                .unwrap_or("");
            chats.push(json!({
                "id": id.to_string(),
                "name": name,
                "username": chat.get("username").and_then(Value::as_str),
                "type": chat.get("type").and_then(Value::as_str).unwrap_or(""),
            }));
        }
        Ok(chats)
    }

    /// Nome do bot (`getMe`), para confirmar o token ao salvar.
    pub fn bot_name(&self, client: &reqwest::blocking::Client) -> Result<String, String> {
        let v = self.call(client, "getMe", json!({}))?;
        Ok(v["result"]["username"].as_str().unwrap_or("").to_string())
    }
}

impl Channel for Telegram {
    fn id(&self) -> &'static str {
        "telegram"
    }

    fn send(&self, client: &reqwest::blocking::Client, notice: &Notice) -> Result<(), String> {
        if self.0.chat_id.is_empty() {
            return Err("Falta o chat id do Telegram".into());
        }
        let r = notice.render();
        let text = if r.body.is_empty() {
            r.title
        } else {
            format!("{}\n\n{}", r.title, r.body)
        };
        self.call(
            client,
            "sendMessage",
            json!({
                "chat_id": self.0.chat_id,
                "text": text,
                "disable_web_page_preview": true,
            }),
        )
        .map(|_| ())
    }
}

pub struct Ntfy(pub NtfyTarget);

impl Channel for Ntfy {
    fn id(&self) -> &'static str {
        "ntfy"
    }

    /// Publica em JSON na raiz do servidor (aceita UTF-8 no título, ao contrário dos headers).
    fn send(&self, client: &reqwest::blocking::Client, notice: &Notice) -> Result<(), String> {
        let r = notice.render();
        let mut req = client
            .post(self.0.server.trim_end_matches('/'))
            .json(&json!({
                "topic": self.0.topic,
                "title": r.title,
                "message": if r.body.is_empty() { r.title.clone() } else { r.body },
                "tags": [notice.kind.ntfy_tags()],
                "priority": notice.kind.ntfy_priority(),
            }));
        if let Some(token) = &self.0.access_token {
            req = req.bearer_auth(token);
        }
        let mut secrets = vec![self.0.topic.as_str()];
        if let Some(t) = &self.0.access_token {
            secrets.push(t.as_str());
        }
        let resp = req.send().map_err(|e| {
            redact(
                &format!("ntfy fora do ar ou bloqueado: {}", e.without_url()),
                &secrets,
            )
        })?;
        if resp.status().is_success() {
            return Ok(());
        }
        let status = resp.status().as_u16();
        let body: Value = resp.json().unwrap_or(Value::Null);
        let msg = body
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("resposta inesperada");
        let hint = match status {
            401 | 403 => " (o tópico é reservado: informe o token de acesso)",
            429 => " (limite de mensagens do servidor ntfy)",
            _ => "",
        };
        Err(redact(&format!("ntfy {status}: {msg}{hint}"), &secrets))
    }
}
