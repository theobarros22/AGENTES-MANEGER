//! Central: um lugar só para projetos de código, conversas com os modelos do
//! gateway e conexões (GitHub). Contrato por ação, igual ao do piloto de
//! orquestração: `{ "action": "...", ...campos }` → JSON.
//!
//! Usado pelo comando Tauri `central_command` e pela rota `POST /api/central`.

pub mod chat;
pub mod github;
pub mod projects;
pub mod store;

#[cfg(test)]
mod tests;

use serde::Serialize;
use serde_json::{json, Value};
use store::{now, CentralState, Conversation, STORE_LOCK};

/// De onde a Central chama os modelos: porta do gateway em execução e a chave do proxy.
pub struct Gateway {
    pub port: Option<u16>,
    pub api_key: String,
}

#[derive(Serialize)]
struct GithubView<'a> {
    connected: bool,
    login: Option<&'a str>,
    name: Option<&'a str>,
    avatar_url: Option<&'a str>,
    scopes: Vec<String>,
    source: Option<&'a str>,
    connected_at: Option<i64>,
    client_id: Option<&'a str>,
    device_scopes: &'static str,
}

fn github_view(state: &CentralState) -> Value {
    let c = state.github.as_ref();
    json!(GithubView {
        connected: c.is_some(),
        login: c.map(|c| c.login.as_str()),
        name: c.and_then(|c| c.name.as_deref()),
        avatar_url: c.and_then(|c| c.avatar_url.as_deref()),
        scopes: c.map(|c| c.scopes.clone()).unwrap_or_default(),
        source: c.map(|c| c.source.as_str()),
        connected_at: c.map(|c| c.connected_at),
        client_id: state.github_client_id.as_deref(),
        device_scopes: github::DEVICE_SCOPES,
    })
}

fn str_field<'a>(payload: &'a Value, key: &str) -> Option<&'a str> {
    payload
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn required<'a>(payload: &'a Value, key: &str) -> Result<&'a str, String> {
    str_field(payload, key).ok_or_else(|| format!("Campo obrigatório ausente: {}", key))
}

async fn save_github(conn: store::GithubConnection) -> Result<Value, String> {
    let _g = STORE_LOCK.lock().await;
    let dir = store::base_dir()?;
    let mut state = store::load_state(&dir)?;
    state.github = Some(conn);
    store::save_state(&dir, &state)?;
    Ok(json!({ "github": github_view(&state) }))
}

async fn github_token() -> Result<String, String> {
    let dir = store::base_dir()?;
    let state = store::load_state(&dir)?;
    let conn = state.github.as_ref().ok_or("Conecte o GitHub primeiro.")?;
    github::decrypt_token(conn)
}

pub async fn execute(payload: Value, gateway: Gateway) -> Result<Value, String> {
    let payload = payload.get("payload").cloned().unwrap_or(payload);
    let action = required(&payload, "action")?.to_string();
    match action.as_str() {
        "overview" => {
            let dir = store::base_dir()?;
            let state = store::load_state(&dir)?;
            let projects: Vec<_> = state.projects.iter().map(projects::view).collect();
            Ok(json!({
                "github": github_view(&state),
                "projects": projects,
                "conversations": store::list_conversations(&dir),
                "gateway_running": gateway.port.is_some(),
            }))
        }

        // ---------- GitHub ----------
        "github_set_client_id" => {
            let id = required(&payload, "client_id")?;
            if !github::valid_client_id(id) {
                return Err("Client ID inválido.".to_string());
            }
            let _g = STORE_LOCK.lock().await;
            let dir = store::base_dir()?;
            let mut state = store::load_state(&dir)?;
            state.github_client_id = Some(id.to_string());
            store::save_state(&dir, &state)?;
            Ok(json!({ "github": github_view(&state) }))
        }
        "github_device_start" => {
            let dir = store::base_dir()?;
            let state = store::load_state(&dir)?;
            let client_id = str_field(&payload, "client_id")
                .map(str::to_string)
                .or(state.github_client_id.clone())
                .ok_or("Informe o Client ID do seu OAuth App do GitHub.")?;
            let start = github::device_start(&client_id).await?;
            if state.github_client_id.as_deref() != Some(client_id.as_str()) {
                let _g = STORE_LOCK.lock().await;
                let mut state = store::load_state(&dir)?;
                state.github_client_id = Some(client_id);
                store::save_state(&dir, &state)?;
            }
            Ok(json!(start))
        }
        "github_device_poll" => match github::device_poll().await? {
            github::PollOutcome::Pending => Ok(json!({ "status": "pending" })),
            github::PollOutcome::Failed(msg) => Ok(json!({ "status": "failed", "error": msg })),
            github::PollOutcome::Token(token) => {
                let conn = github::connect_with_token(&token, "device_flow").await?;
                let mut out = save_github(conn).await?;
                out["status"] = json!("connected");
                Ok(out)
            }
        },
        "github_device_cancel" => {
            github::cancel_device().await;
            Ok(json!({ "ok": true }))
        }
        "github_import_gh" => {
            let token = tokio::task::spawn_blocking(github::token_from_gh_cli)
                .await
                .map_err(|e| e.to_string())??;
            let conn = github::connect_with_token(&token, "gh_cli").await?;
            save_github(conn).await
        }
        "github_save_token" => {
            let token = required(&payload, "token")?;
            let conn = github::connect_with_token(token, "token").await?;
            save_github(conn).await
        }
        "github_logout" => {
            let _g = STORE_LOCK.lock().await;
            let dir = store::base_dir()?;
            let mut state = store::load_state(&dir)?;
            state.github = None;
            store::save_state(&dir, &state)?;
            Ok(json!({ "github": github_view(&state) }))
        }
        "github_repos" => {
            let token = github_token().await?;
            Ok(json!({ "repos": github::list_repos(&token).await? }))
        }
        "github_clone" => {
            let full_name = required(&payload, "full_name")?;
            let parent = required(&payload, "parent_dir")?;
            let token = github_token().await?;
            let path = github::clone(&token, full_name, parent).await?;
            let project = projects::new_project(&path)?;
            add_project(project).await
        }

        // ---------- Projetos ----------
        "project_add" => {
            let project = projects::new_project(required(&payload, "path")?)?;
            add_project(project).await
        }
        "project_remove" => {
            let id = required(&payload, "id")?;
            let _g = STORE_LOCK.lock().await;
            let dir = store::base_dir()?;
            let mut state = store::load_state(&dir)?;
            state.projects.retain(|p| p.id != id);
            store::save_state(&dir, &state)?;
            Ok(json!({ "ok": true }))
        }
        "projects_discover" => {
            let hits = tokio::task::spawn_blocking(projects::discover)
                .await
                .map_err(|e| e.to_string())??;
            Ok(json!({ "hits": hits }))
        }
        "drives_list" => Ok(json!({ "drives": projects::drives() })),
        "fs_list" => {
            let path = required(&payload, "path")?.to_string();
            let (path, parent, entries) =
                tokio::task::spawn_blocking(move || projects::list_dir(&path))
                    .await
                    .map_err(|e| e.to_string())??;
            Ok(json!({ "path": path, "parent": parent, "entries": entries }))
        }
        "projects_scan" => {
            let root = required(&payload, "root")?.to_string();
            let depth = payload.get("depth").and_then(Value::as_u64).unwrap_or(2) as usize;
            let hits = tokio::task::spawn_blocking(move || projects::scan_depth(&root, depth))
                .await
                .map_err(|e| e.to_string())??;
            Ok(json!({ "hits": hits }))
        }

        // ---------- Conversas ----------
        "conversation_list" => Ok(json!({
            "conversations": store::list_conversations(&store::base_dir()?)
        })),
        "conversation_get" => {
            let conv = store::load_conversation(&store::base_dir()?, required(&payload, "id")?)?;
            Ok(json!({ "conversation": conv }))
        }
        "conversation_delete" => {
            let _g = STORE_LOCK.lock().await;
            store::delete_conversation(&store::base_dir()?, required(&payload, "id")?)?;
            Ok(json!({ "ok": true }))
        }
        "conversation_send" => send(&payload, &gateway).await,

        other => Err(format!("Ação desconhecida: {}", other)),
    }
}

async fn add_project(project: store::Project) -> Result<Value, String> {
    let _g = STORE_LOCK.lock().await;
    let dir = store::base_dir()?;
    let mut state = store::load_state(&dir)?;
    if let Some(existing) = state.projects.iter().find(|p| p.path == project.path) {
        return Ok(json!({ "project": projects::view(existing), "existing": true }));
    }
    let view = projects::view(&project);
    state.projects.push(project);
    store::save_state(&dir, &state)?;
    Ok(json!({ "project": view, "existing": false }))
}

async fn send(payload: &Value, gateway: &Gateway) -> Result<Value, String> {
    let text = chat::validate_user_text(required(payload, "text")?)?;
    let port = gateway
        .port
        .ok_or("O proxy não está em execução. Inicie-o na página Proxy da API.")?;
    let dir = store::base_dir()?;

    // 1) Grava a mensagem do usuário (cria a conversa se preciso).
    let (conv, project_ctx) = {
        let _g = STORE_LOCK.lock().await;
        let state = store::load_state(&dir)?;
        let mut conv = match str_field(payload, "id") {
            Some(id) => store::load_conversation(&dir, id)?,
            None => Conversation {
                id: uuid::Uuid::new_v4().to_string(),
                title: chat::title_from(&text),
                project_id: str_field(payload, "project_id").map(str::to_string),
                model: String::new(),
                created_at: now(),
                updated_at: now(),
                messages: vec![],
            },
        };
        if let Some(model) = str_field(payload, "model") {
            conv.model = model.to_string();
        }
        if conv.model.is_empty() {
            return Err("Escolha um modelo.".to_string());
        }
        let project_ctx = match conv.project_id.as_deref() {
            Some(pid) => Some(
                state
                    .projects
                    .iter()
                    .find(|p| p.id == pid)
                    .map(projects::context)
                    .ok_or("O projeto desta conversa foi removido da Central.")?,
            ),
            None => None,
        };
        conv.messages.push(store::ChatMessage {
            role: "user".into(),
            content: text,
            at: now(),
            model: None,
            usage: None,
            duration_ms: None,
        });
        conv.updated_at = now();
        store::save_conversation(&dir, &conv)?;
        (conv, project_ctx)
    };

    // 2) Chama o modelo sem segurar o lock.
    let messages = chat::build_messages(&conv, project_ctx.as_deref());
    let reply = chat::complete(port, &gateway.api_key, &conv.model, messages).await;

    // 3) Anexa a resposta.
    let _g = STORE_LOCK.lock().await;
    let mut conv = store::load_conversation(&dir, &conv.id)?;
    conv.messages.push(reply);
    conv.updated_at = now();
    store::save_conversation(&dir, &conv)?;
    Ok(json!({ "conversation": conv }))
}

#[tauri::command]
pub async fn central_command(
    state: tauri::State<'_, crate::commands::proxy::ProxyServiceState>,
    payload: Value,
) -> Result<Value, String> {
    let port = match state.primary_axum_server().await {
        Some(server) if *server.is_running.read().await => Some(server.port),
        _ => None,
    };
    let api_key = crate::modules::config::load_app_config()
        .map(|c| c.proxy.api_key)
        .unwrap_or_default();
    execute(payload, Gateway { port, api_key }).await
}
