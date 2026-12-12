//! Git and process helpers for the orchestration pilot. Everything is synchronous and bounded
//! by explicit timeouts; callers run them outside of the state lock.
use std::fs::File;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const GIT_TIMEOUT: Duration = Duration::from_secs(120);

fn base_git(cwd: &Path) -> Command {
    let mut command = Command::new("git");
    // Task worktrees live under the app data dir; deep repositories easily pass the
    // 260-character Windows path limit there unless Git uses long paths.
    #[cfg(windows)]
    command.args(["-c", "core.longpaths=true"]);
    command
        .arg("-C")
        .arg(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        // Never let an inherited repository override the directory we target.
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE");
    hide_window(&mut command);
    command
}

#[cfg(windows)]
fn hide_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW
}

#[cfg(not(windows))]
fn hide_window(_command: &mut Command) {}

/// Runs `git -C cwd args...` and returns trimmed stdout, or stderr as the error.
pub fn git(cwd: &Path, args: &[&str]) -> Result<String, String> {
    let mut command = base_git(cwd);
    command.args(args);
    let output = output_with_timeout(command, GIT_TIMEOUT)
        .map_err(|e| format!("git {}: {e}", args.join(" ")))?;
    if !output.status.success() {
        return Err(format!(
            "git {} falhou: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_string())
}

fn output_with_timeout(
    mut command: Command,
    timeout: Duration,
) -> Result<std::process::Output, String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = command.spawn().map_err(|e| e.to_string())?;
    let (tx, rx) = std::sync::mpsc::channel();
    let id = child.id();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    match rx.recv_timeout(timeout) {
        Ok(result) => result.map_err(|e| e.to_string()),
        Err(_) => {
            kill_tree(id);
            Err(format!("excedeu {}s", timeout.as_secs()))
        }
    }
}

pub fn resolve_commit(repo: &Path, rev: &str) -> Result<String, String> {
    if rev.starts_with('-') {
        return Err("Referência inválida".into());
    }
    git(
        repo,
        &["rev-parse", "--verify", &format!("{rev}^{{commit}}")],
    )
}

pub fn head(dir: &Path) -> Result<String, String> {
    git(dir, &["rev-parse", "HEAD"])
}

/// Porcelain status; `tracked_only` ignores untracked build outputs.
///
/// `--no-optional-locks`: a plain `git status` refreshes the index and briefly holds
/// `index.lock`. The panel polls the task (and its worktree status) while the agent works
/// there, and an agent's `git add`/`git commit` that hit that moment failed with
/// "index.lock: File exists", ending the attempt for no reason.
pub fn status(dir: &Path, tracked_only: bool) -> Result<String, String> {
    let untracked = if tracked_only {
        "--untracked-files=no"
    } else {
        "--untracked-files=all"
    };
    git(
        dir,
        &["--no-optional-locks", "status", "--porcelain", untracked],
    )
}

pub struct ShellRun {
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub duration_ms: u64,
}

/// Runs a project-authorized shell command with stdout/stderr redirected to `log`.
/// The process group is killed on timeout so no stray child keeps the checkout busy.
pub fn run_shell(
    command_line: &str,
    cwd: &Path,
    envs: &[(&str, String)],
    log: &Path,
    timeout: Duration,
) -> Result<ShellRun, String> {
    let out = File::create(log).map_err(|e| format!("log {}: {e}", log.display()))?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    let mut command = {
        // cmd.exe does not follow the MSVC argument-quoting rules that `arg` applies, so a
        // command with quotes (e.g. `npm test -- "a b"`) would arrive mangled. Pass the line
        // verbatim: `/S /C "<line>"` makes cmd strip only the outer pair of quotes.
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("cmd");
        c.raw_arg(format!("/S /C \"{command_line}\""));
        c
    };
    #[cfg(not(windows))]
    let mut command = {
        use std::os::unix::process::CommandExt;
        let mut c = Command::new("sh");
        c.arg("-c").arg(command_line).process_group(0);
        c
    };
    command
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err))
        .env("GIT_TERMINAL_PROMPT", "0")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE");
    for (key, value) in envs {
        command.env(key, value);
    }
    hide_window(&mut command);
    let started = Instant::now();
    let mut child = command
        .spawn()
        .map_err(|e| format!("não foi possível iniciar `{command_line}`: {e}"))?;
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return Ok(ShellRun {
                exit_code: status.code(),
                timed_out: false,
                duration_ms: started.elapsed().as_millis() as u64,
            });
        }
        if started.elapsed() >= timeout {
            kill_tree(child.id());
            let _ = child.kill();
            let _ = child.wait();
            return Ok(ShellRun {
                exit_code: None,
                timed_out: true,
                duration_ms: started.elapsed().as_millis() as u64,
            });
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn kill_tree(pid: u32) {
    #[cfg(windows)]
    {
        let mut c = Command::new("taskkill");
        c.args(["/PID", &pid.to_string(), "/T", "/F"]);
        hide_window(&mut c);
        let _ = c.output();
    }
    #[cfg(not(windows))]
    {
        // Negative PID targets the process group created with `process_group(0)`.
        let _ = Command::new("kill")
            .args(["-KILL", "--", &format!("-{pid}")])
            .output();
        let _ = Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .output();
    }
}
