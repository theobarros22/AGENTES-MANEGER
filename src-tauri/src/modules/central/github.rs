//! Login no GitHub para a Central.
//!
//! Três jeitos, todos terminam num token validado em `GET /user` e guardado cifrado:
//! 1. OAuth device flow com o Client ID de um OAuth App do próprio usuário
//!    (não usamos o Client ID de outro aplicativo, como o do `gh`).
//! 2. Importar o token do `gh` CLI já logado (`gh auth token`).
//! 3. Colar um token pessoal (fine-grained ou clássico).

use super::store::{now, GithubConnection};
use serde::Serialize;
use serde_json::Value;
use std::process::Command;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

const API: &str = "https://api.github.com";
const USER_AGENT: &str = "agentes-maneger-central";
pub const DEVICE_SCOPES: &str = "repo read:user read:org workflow";

struct PendingDevice {
    client_id: String,
    device_code: String,
    interval: u64,
    expires_at: Instant,
    next_poll_at: Instant,
}

static PENDING: Mutex<Option<PendingDevice>> = Mutex::const_new(None);

#[derive(Debug, Serialize)]
pub struct DeviceStart {
    pub user_code: String,
    pub verification_uri: String,
    pub interval: u64,
    pub expires_in: u64,
}

#[derive(Debug, Serialize)]
pub struct Repo {
    pub full_name: String,
    pub private: bool,
    pub description: Option<String>,
    pub default_branch: Option<String>,
    pub updated_at: Option<String>,
    pub html_url: Option<String>,
    pub clone_url: Option<String>,
}

pub enum PollOutcome {
    Pending,
    Token(String),
    Failed(String),
}

/// Cliente HTTP compartilhado do app (respeita o proxy de saída configurado),
/// sem emulação de navegador.
fn client() -> Result<rquest::Client, String> {
    Ok(crate::utils::http::get_standard_client())
}

pub fn valid_client_id(id: &str) -> bool {
    let id = id.trim();
    (8..=64).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
}

pub async fn device_start(client_id: &str) -> Result<DeviceStart, String> {
    let client_id = client_id.trim();
    if !valid_client_id(client_id) {
        return Err(
            "Client ID inválido. Copie o Client ID do seu OAuth App no GitHub.".to_string(),
        );
    }
    let resp = client()?
        .post("https://github.com/login/device/code")
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/json")
        .form(&[("client_id", client_id), ("scope", DEVICE_SCOPES)])
        .send()
        .await
        .map_err(|e| format!("Falha ao falar com o GitHub: {}", e))?;
    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("Resposta inválida do GitHub: {}", e))?;
    if let Some(err) = body.get("error").and_then(Value::as_str) {
        return Err(match err {
            "device_flow_disabled" => "O device flow está desativado neste OAuth App. Ative \"Enable Device Flow\" nas configurações do app no GitHub.".to_string(),
            "incorrect_client_credentials" => "O GitHub não reconheceu esse Client ID.".to_string(),
            other => format!("O GitHub recusou o login: {}", body.get("error_description").and_then(Value::as_str).unwrap_or(other)),
        });
    }
    let s = |k: &str| body.get(k).and_then(Value::as_str).map(str::to_string);
    let n = |k: &str, d: u64| body.get(k).and_then(Value::as_u64).unwrap_or(d);
    let device_code = s("device_code").ok_or("O GitHub não devolveu device_code.")?;
    let start = DeviceStart {
        user_code: s("user_code").ok_or("O GitHub não devolveu o código.")?,
        verification_uri: s("verification_uri")
            .unwrap_or_else(|| "https://github.com/login/device".into()),
        interval: n("interval", 5).max(1),
        expires_in: n("expires_in", 900),
    };
    *PENDING.lock().await = Some(PendingDevice {
        client_id: client_id.to_string(),
        device_code,
        interval: start.interval,
        expires_at: Instant::now() + Duration::from_secs(start.expires_in),
        next_poll_at: Instant::now(),
    });
    Ok(start)
}

/// Uma rodada de verificação. O frontend chama a cada `interval` segundos; se
/// chamar cedo demais, respondemos `Pending` sem consultar o GitHub.
pub async fn device_poll() -> Result<PollOutcome, String> {
    let mut guard = PENDING.lock().await;
    let Some(pending) = guard.as_mut() else {
        return Err("Nenhum login em andamento. Comece de novo.".to_string());
    };
    if Instant::now() >= pending.expires_at {
        *guard = None;
        return Ok(PollOutcome::Failed(
            "O código expirou. Comece de novo.".to_string(),
        ));
    }
    if Instant::now() < pending.next_poll_at {
        return Ok(PollOutcome::Pending);
    }
    let resp = client()?
        .post("https://github.com/login/oauth/access_token")
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/json")
        .form(&[
            ("client_id", pending.client_id.as_str()),
            ("device_code", pending.device_code.as_str()),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ])
        .send()
        .await
        .map_err(|e| format!("Falha ao falar com o GitHub: {}", e))?;
    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("Resposta inválida do GitHub: {}", e))?;
    if let Some(token) = body.get("access_token").and_then(Value::as_str) {
        *guard = None;
        return Ok(PollOutcome::Token(token.to_string()));
    }
    match body.get("error").and_then(Value::as_str).unwrap_or("") {
        "authorization_pending" => {
            pending.next_poll_at = Instant::now() + Duration::from_secs(pending.interval);
            Ok(PollOutcome::Pending)
        }
        "slow_down" => {
            pending.interval = body
                .get("interval")
                .and_then(Value::as_u64)
                .unwrap_or(pending.interval + 5);
            pending.next_poll_at = Instant::now() + Duration::from_secs(pending.interval);
            Ok(PollOutcome::Pending)
        }
        "expired_token" => {
            *guard = None;
            Ok(PollOutcome::Failed(
                "O código expirou. Comece de novo.".to_string(),
            ))
        }
        "access_denied" => {
            *guard = None;
            Ok(PollOutcome::Failed(
                "O acesso foi negado no GitHub.".to_string(),
            ))
        }
        other => {
            *guard = None;
            Ok(PollOutcome::Failed(format!(
                "O GitHub recusou o login: {}",
                other
            )))
        }
    }
}

pub async fn cancel_device() {
    *PENDING.lock().await = None;
}

/// Lê o token do `gh` CLI já autenticado nesta máquina.
pub fn token_from_gh_cli() -> Result<String, String> {
    let mut cmd = Command::new("gh");
    cmd.args(["auth", "token", "--hostname", "github.com"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|_| {
        "O gh CLI não foi encontrado. Instale em https://cli.github.com e rode `gh auth login`."
            .to_string()
    })?;
    let token = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || token.is_empty() {
        return Err("O gh CLI não está logado. Rode `gh auth login` e tente de novo.".to_string());
    }
    Ok(token)
}

/// Valida o token e monta a conexão (com o token já cifrado).
pub async fn connect_with_token(token: &str, source: &str) -> Result<GithubConnection, String> {
    let token = token.trim();
    if token.is_empty() || token.len() > 512 || token.chars().any(char::is_whitespace) {
        return Err("Token inválido.".to_string());
    }
    let resp = client()?
        .get(format!("{}/user", API))
        .bearer_auth(token)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|e| format!("Falha ao falar com o GitHub: {}", e))?;
    let status = resp.status();
    let scopes: Vec<String> = resp
        .headers()
        .get("x-oauth-scopes")
        .and_then(|v| v.to_str().ok())
        .map(|s| {
            s.split(',')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect()
        })
        .unwrap_or_default();
    if status.as_u16() == 401 {
        return Err(
            "O GitHub recusou o token (401). Ele pode ter expirado ou sido revogado.".to_string(),
        );
    }
    if !status.is_success() {
        return Err(format!(
            "O GitHub respondeu HTTP {} ao validar o token.",
            status.as_u16()
        ));
    }
    let user: Value = resp
        .json()
        .await
        .map_err(|e| format!("Resposta inválida do GitHub: {}", e))?;
    let login = user
        .get("login")
        .and_then(Value::as_str)
        .ok_or("O GitHub não devolveu o login.")?
        .to_string();
    Ok(GithubConnection {
        login,
        name: user.get("name").and_then(Value::as_str).map(str::to_string),
        avatar_url: user
            .get("avatar_url")
            .and_then(Value::as_str)
            .map(str::to_string),
        scopes,
        source: source.to_string(),
        token_enc: crate::utils::crypto::encrypt_string(token)?,
        connected_at: now(),
    })
}

pub fn decrypt_token(conn: &GithubConnection) -> Result<String, String> {
    crate::utils::crypto::decrypt_string(&conn.token_enc)
        .map_err(|_| "Não foi possível decifrar o token do GitHub. Conecte de novo.".to_string())
}

pub async fn list_repos(token: &str) -> Result<Vec<Repo>, String> {
    let resp = client()?
        .get(format!(
            "{}/user/repos?per_page=100&sort=updated&affiliation=owner,collaborator,organization_member",
            API
        ))
        .bearer_auth(token)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|e| format!("Falha ao falar com o GitHub: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!(
            "O GitHub respondeu HTTP {} ao listar repositórios.",
            resp.status().as_u16()
        ));
    }
    let items: Vec<Value> = resp
        .json()
        .await
        .map_err(|e| format!("Resposta inválida do GitHub: {}", e))?;
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    Ok(items
        .iter()
        .filter_map(|v| {
            Some(Repo {
                full_name: s(v, "full_name")?,
                private: v.get("private").and_then(Value::as_bool).unwrap_or(false),
                description: s(v, "description"),
                default_branch: s(v, "default_branch"),
                updated_at: s(v, "updated_at"),
                html_url: s(v, "html_url"),
                clone_url: s(v, "clone_url"),
            })
        })
        .collect())
}

pub fn valid_full_name(full_name: &str) -> bool {
    let mut parts = full_name.split('/');
    let ok = |p: Option<&str>| {
        p.map(|p| {
            !p.is_empty()
                && p != "."
                && p != ".."
                && p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        })
        .unwrap_or(false)
    };
    ok(parts.next()) && ok(parts.next()) && parts.next().is_none()
}

/// Clona `owner/repo` em `parent/repo`. O token vai por variável de ambiente
/// (`GIT_CONFIG_*`), não fica no `.git/config` nem na linha de comando.
pub async fn clone(token: &str, full_name: &str, parent: &str) -> Result<String, String> {
    use base64::Engine;
    if !valid_full_name(full_name) {
        return Err("Nome de repositório inválido.".to_string());
    }
    let parent = std::path::PathBuf::from(parent.trim());
    if !parent.is_dir() {
        return Err(format!(
            "A pasta de destino não existe: {}",
            parent.display()
        ));
    }
    let repo_name = full_name.split('/').nth(1).unwrap_or(full_name);
    let dest = parent.join(repo_name);
    if dest.exists() {
        return Err(format!("Já existe uma pasta em {}", dest.display()));
    }
    let basic =
        base64::engine::general_purpose::STANDARD.encode(format!("x-access-token:{}", token));
    let url = format!("https://github.com/{}.git", full_name);
    let dest_str = dest.to_string_lossy().to_string();
    let out = tokio::task::spawn_blocking(move || {
        let mut cmd = Command::new("git");
        cmd.args(["clone", "--", &url, &dest_str])
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "http.https://github.com/.extraheader")
            .env(
                "GIT_CONFIG_VALUE_0",
                format!("Authorization: Basic {}", basic),
            );
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        cmd.output()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|_| "O git não foi encontrado no PATH.".to_string())?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).replace(token, "***");
        return Err(format!("git clone falhou: {}", err.trim()));
    }
    Ok(dest.to_string_lossy().to_string())
}
