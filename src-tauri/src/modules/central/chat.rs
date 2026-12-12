//! Conversas da Central: chat com um modelo pelo gateway local
//! (`/v1/chat/completions`, chave do proxy), opcionalmente presas a um projeto.

use super::store::{now, ChatMessage, Conversation, Usage};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const HISTORY_MAX_MESSAGES: usize = 40;
const MESSAGE_MAX_CHARS: usize = 60_000;
const TIMEOUT_SECS: u64 = 300;

const SYSTEM_PROMPT: &str = "Você é o assistente de programação da Central do AGENTES MANEGER. \
Responda no idioma do usuário (normalmente português do Brasil), de forma direta. \
Quando sugerir mudanças de código, mostre o arquivo e o trecho exato em blocos de código. \
Você ainda não executa comandos nem edita arquivos: diga claramente o que o usuário deve rodar ou mudar.";

pub fn title_from(text: &str) -> String {
    let line = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("Nova conversa")
        .trim();
    let mut title: String = line.chars().take(60).collect();
    if line.chars().count() > 60 {
        title.push('…');
    }
    title
}

pub fn build_messages(conv: &Conversation, project_context: Option<&str>) -> Vec<Value> {
    let mut system = SYSTEM_PROMPT.to_string();
    if let Some(ctx) = project_context {
        system.push_str("\n\nContexto do projeto aberto nesta conversa:\n");
        system.push_str(ctx);
    }
    let mut out = vec![json!({ "role": "system", "content": system })];
    let history: Vec<&ChatMessage> = conv
        .messages
        .iter()
        .filter(|m| m.role == "user" || m.role == "assistant")
        .collect();
    let start = history.len().saturating_sub(HISTORY_MAX_MESSAGES);
    for m in &history[start..] {
        out.push(json!({ "role": m.role, "content": m.content }));
    }
    out
}

fn message_text(body: &Value) -> Option<String> {
    let content = body.pointer("/choices/0/message/content")?;
    if let Some(text) = content.as_str() {
        return Some(text.to_string());
    }
    let joined: String = content
        .as_array()?
        .iter()
        .filter_map(|p| p.get("text").and_then(Value::as_str))
        .collect();
    (!joined.is_empty()).then_some(joined)
}

fn usage(body: &Value) -> Option<Usage> {
    let u = body.get("usage")?;
    let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
    let (p, c) = (n("prompt_tokens"), n("completion_tokens"));
    Some(Usage {
        prompt_tokens: p,
        completion_tokens: c,
        total_tokens: u
            .get("total_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(p + c),
    })
}

pub fn validate_user_text(text: &str) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Escreva o pedido.".to_string());
    }
    if text.chars().count() > MESSAGE_MAX_CHARS {
        return Err("Mensagem longa demais.".to_string());
    }
    Ok(text.to_string())
}

/// Chama o gateway e devolve a mensagem do assistente (ou de erro, para ficar no histórico).
pub async fn complete(port: u16, api_key: &str, model: &str, messages: Vec<Value>) -> ChatMessage {
    let started = Instant::now();
    let result = call_gateway(port, api_key, model, messages).await;
    let duration_ms = Some(started.elapsed().as_millis() as u64);
    match result {
        Ok((text, usage)) => ChatMessage {
            role: "assistant".into(),
            content: text,
            at: now(),
            model: Some(model.to_string()),
            usage,
            duration_ms,
        },
        Err(e) => ChatMessage {
            role: "error".into(),
            content: e,
            at: now(),
            model: Some(model.to_string()),
            usage: None,
            duration_ms,
        },
    }
}

async fn call_gateway(
    port: u16,
    api_key: &str,
    model: &str,
    messages: Vec<Value>,
) -> Result<(String, Option<Usage>), String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(TIMEOUT_SECS))
        .no_proxy()
        .build()
        .map_err(|e| format!("Falha ao criar o cliente HTTP: {}", e))?;
    let mut req = client
        .post(format!("http://127.0.0.1:{}/v1/chat/completions", port))
        .json(&json!({ "model": model, "messages": messages, "stream": false }));
    if !api_key.trim().is_empty() {
        req = req.bearer_auth(api_key.trim());
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Falha ao chamar o gateway local: {}", e))?;
    let status = resp.status();
    let body: Value = resp.json().await.map_err(|e| {
        format!(
            "Resposta inválida do gateway (HTTP {}): {}",
            status.as_u16(),
            e
        )
    })?;
    if !status.is_success() {
        let detail = body
            .pointer("/error/message")
            .and_then(Value::as_str)
            .or_else(|| body.get("error").and_then(Value::as_str))
            .unwrap_or("erro desconhecido");
        return Err(format!(
            "O gateway recusou o pedido (HTTP {}): {}",
            status.as_u16(),
            detail
        ));
    }
    let text = message_text(&body).ok_or("O modelo não devolveu texto.")?;
    Ok((text, usage(&body)))
}
