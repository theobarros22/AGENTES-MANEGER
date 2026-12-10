//! Native CLI supervision is isolated from the API proxy/model router.
use serde_json::Value;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

const SUPERVISOR: &str = include_str!("../../../native_agents/manager.py");
static RUNTIME_WRITE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn local_runtime() -> Result<(std::path::PathBuf, std::ffi::OsString), String> {
    let root = dirs::data_local_dir()
        .ok_or("Diretório local indisponível")?
        .join("AGENTES-MANEGER");
    let python = std::env::var_os("AGENTES_PYTHON").unwrap_or_else(|| {
        if cfg!(windows) {
            "python.exe".into()
        } else {
            "python3".into()
        }
    });
    Ok((root, python))
}

pub async fn execute(payload: Value) -> Result<Value, String> {
    let (root, python) = local_runtime()?;
    execute_at(payload, root, python).await
}

fn encode_payload(payload: Value) -> Result<Vec<u8>, String> {
    let input = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
    if input.len() > 150_000 {
        return Err("Solicitação excede 150 KB".into());
    }
    Ok(input)
}

async fn spawn_bridge(
    root: std::path::PathBuf,
    python: std::ffi::OsString,
    stream: bool,
) -> Result<tokio::process::Child, String> {
    let runtime = root.join("runtime");
    tokio::fs::create_dir_all(&runtime)
        .await
        .map_err(|e| e.to_string())?;
    use sha2::{Digest, Sha256};
    let hash = format!("{:x}", Sha256::digest(SUPERVISOR.as_bytes()));
    let script = runtime.join(format!(
        "supervisor-{}-{}.py",
        &hash[..16],
        std::process::id()
    ));
    {
        let _write_guard = RUNTIME_WRITE.lock().await;
        if tokio::fs::read(&script).await.ok().as_deref() != Some(SUPERVISOR.as_bytes()) {
            tokio::fs::write(&script, SUPERVISOR)
                .await
                .map_err(|e| e.to_string())?;
        }
    }
    let mut command = tokio::process::Command::new(python);
    command
        .arg(&script)
        .arg("--data")
        .arg(root.join("data"))
        .arg(if stream { "bridge-stream" } else { "bridge" })
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(if stream { Stdio::null() } else { Stdio::piped() })
        .kill_on_drop(true);
    #[cfg(target_os = "windows")]
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW; native login opens its own console.
    command.spawn().map_err(|e| format!("Python 3.11+ necessário: {e}"))
}

async fn execute_at(
    payload: Value,
    root: std::path::PathBuf,
    python: std::ffi::OsString,
) -> Result<Value, String> {
    let input = encode_payload(payload)?;
    let mut child = spawn_bridge(root, python, false).await?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or("Entrada do supervisor indisponível")?;
    let operation = async {
        stdin.write_all(&input).await.map_err(|e| e.to_string())?;
        drop(stdin);
        child.wait_with_output().await.map_err(|e| e.to_string())
    };
    let output = tokio::time::timeout(std::time::Duration::from_secs(60), operation)
        .await
        .map_err(|_| "Supervisor excedeu o tempo máximo de resposta".to_string())??;
    if !output.status.success() {
        return Err("Supervisor não iniciou corretamente. Verifique Python 3.11+ e as permissões do diretório local.".into());
    }
    let reply: Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "Resposta inválida do supervisor".to_string())?;
    decode_reply(reply)
}

fn decode_reply(reply: Value) -> Result<Value, String> {
    if reply["ok"].as_bool() != Some(true) {
        return Err(reply["error"]
            .as_str()
            .unwrap_or("Falha no supervisor")
            .to_string());
    }
    Ok(reply["value"].clone())
}

#[tauri::command]
pub async fn native_agents_command(payload: Value) -> Result<Value, String> {
    execute(payload).await
}

#[tauri::command]
pub async fn native_agents_stream(
    payload: Value,
    on_chunk: tauri::ipc::Channel<Value>,
) -> Result<Value, String> {
    if payload["action"].as_str() != Some("nvidia_run") {
        return Err("Ação de streaming não suportada.".into());
    }
    let input = encode_payload(payload)?;
    let (root, python) = local_runtime()?;
    let mut child = spawn_bridge(root, python, true).await?;
    let mut stdin = child.stdin.take().ok_or("Entrada do supervisor indisponível")?;
    let stdout = child.stdout.take().ok_or("Saída do supervisor indisponível")?;
    let operation = async {
        stdin.write_all(&input).await.map_err(|e| e.to_string())?;
        drop(stdin);
        let mut lines = BufReader::new(stdout).lines();
        let mut reply = None;
        while let Some(line) = lines.next_line().await.map_err(|e| e.to_string())? {
            let event: Value = serde_json::from_str(&line)
                .map_err(|_| "Resposta inválida do supervisor".to_string())?;
            if event["ok"].is_boolean() {
                reply = Some(event);
                break;
            }
            on_chunk.send(event).map_err(|_| "Canal de streaming fechado".to_string())?;
        }
        if !child.wait().await.map_err(|e| e.to_string())?.success() {
            return Err("A transmissão foi interrompida pelo supervisor.".into());
        }
        decode_reply(reply.ok_or("O supervisor encerrou a transmissão sem confirmação.")?)
    };
    tokio::time::timeout(std::time::Duration::from_secs(300), operation)
        .await
        .map_err(|_| "A transmissão excedeu cinco minutos".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn real_bridge_persists_profile_without_exposing_credentials() {
        let directory = tempfile::tempdir().unwrap();
        let python: std::ffi::OsString = if cfg!(windows) {
            "python.exe".into()
        } else {
            "python3".into()
        };
        let root = directory.path().join("manager");
        let action = async {
            let created = execute_at(
                serde_json::json!({"action":"add", "provider":"codex", "label":"Offline test"}),
                root.clone(),
                python.clone(),
            )
            .await
            .unwrap();
            assert_eq!(created["label"], "Offline test");
            assert!(!std::path::Path::new(created["home"].as_str().unwrap())
                .join("auth.json")
                .exists());
            let snapshot = execute_at(serde_json::json!({"action":"snapshot"}), root, python)
                .await
                .unwrap();
            assert_eq!(snapshot["profiles"].as_array().unwrap().len(), 1);
            assert!(snapshot["profiles"][0].get("token").is_none());
        };
        tokio::time::timeout(std::time::Duration::from_secs(120), action)
            .await
            .unwrap();
    }
}
