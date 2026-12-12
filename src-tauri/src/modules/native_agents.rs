//! Native CLI supervision is isolated from the API proxy/model router.
use serde_json::Value;
use std::process::Stdio;
use tokio::io::AsyncWriteExt;

const SUPERVISOR: &str = include_str!("../../../native_agents/manager.py");
static RUNTIME_WRITE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub async fn execute(payload: Value) -> Result<Value, String> {
    let root = dirs::data_local_dir()
        .ok_or("Diretório local indisponível")?
        .join("AGENTES-MANEGER");
    if let Some(python) = std::env::var_os("AGENTES_PYTHON") {
        return execute_at(payload, root, python).await;
    }
    if cfg!(windows) {
        // python.exe is often missing from PATH (or is the Microsoft Store stub) while the
        // `py` launcher that ships with the python.org installer is present.
        match execute_at(payload.clone(), root.clone(), "python.exe".into()).await {
            // Not on PATH, or the Microsoft Store alias that only prints an install hint.
            Err(e) if e.starts_with(PYTHON_MISSING) || e.contains("Microsoft Store") => {
                execute_with(payload, root, "py".into(), &["-3"]).await
            }
            other => other,
        }
    } else {
        execute_at(payload, root, "python3".into()).await
    }
}

const PYTHON_MISSING: &str = "Python 3.11+ necessário";

async fn execute_at(
    payload: Value,
    root: std::path::PathBuf,
    python: std::ffi::OsString,
) -> Result<Value, String> {
    execute_with(payload, root, python, &[]).await
}

async fn execute_with(
    payload: Value,
    root: std::path::PathBuf,
    python: std::ffi::OsString,
    python_args: &[&str],
) -> Result<Value, String> {
    let input = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
    if input.len() > 150_000 {
        return Err("Solicitação excede 150 KB".into());
    }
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
        .args(python_args)
        .arg(&script)
        .arg("--data")
        .arg(root.join("data"))
        .arg("bridge")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(target_os = "windows")]
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW; native login opens its own console.
    let mut child = command
        .spawn()
        .map_err(|e| format!("{PYTHON_MISSING}: {e}"))?;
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
        // Show the interpreter's own message (wrong Python version, Store stub, permissions).
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .map(|l| format!(" Detalhe: {}", l.trim()))
            .unwrap_or_default();
        return Err(format!(
            "Supervisor não iniciou corretamente. Verifique Python 3.11+ e as permissões do diretório local.{detail}"
        ));
    }
    let reply: Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "Resposta inválida do supervisor".to_string())?;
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
