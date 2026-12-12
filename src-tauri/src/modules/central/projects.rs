//! Projetos de código: pastas locais (normalmente repositórios git) registradas
//! na Central. Também gera o contexto do projeto usado nas conversas.

use super::store::{now, Project};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;

const CONTEXT_FILE_MAX_CHARS: usize = 4_000;
const CONTEXT_MAX_ENTRIES: usize = 80;
const SCAN_MAX_RESULTS: usize = 200;

#[derive(Debug, Clone, Serialize)]
pub struct ProjectView {
    #[serde(flatten)]
    pub project: Project,
    pub exists: bool,
    pub is_git: bool,
    pub branch: Option<String>,
    pub head: Option<String>,
    pub last_commit: Option<String>,
    pub changed_files: Option<usize>,
    pub remote: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanHit {
    pub name: String,
    pub path: String,
    pub remote: Option<String>,
}

pub(crate) fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(dir).args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// Remove credenciais embutidas (`https://user:token@host/...`).
pub(crate) fn redact_remote(url: &str) -> String {
    if let Some(scheme_end) = url.find("://") {
        let rest = &url[scheme_end + 3..];
        if let Some(at) = rest.find('@') {
            let slash = rest.find('/').unwrap_or(rest.len());
            if at < slash {
                return format!("{}{}", &url[..scheme_end + 3], &rest[at + 1..]);
            }
        }
    }
    url.to_string()
}

/// `owner/repo` de um remoto do GitHub (https ou ssh).
pub(crate) fn github_repo_from_remote(url: &str) -> Option<String> {
    let url = redact_remote(url);
    let rest = url
        .strip_prefix("https://github.com/")
        .or_else(|| url.strip_prefix("http://github.com/"))
        .or_else(|| url.strip_prefix("git@github.com:"))
        .or_else(|| url.strip_prefix("ssh://git@github.com/"))?;
    let rest = rest.trim_end_matches('/').trim_end_matches(".git");
    let mut parts = rest.split('/');
    let (owner, repo) = (parts.next()?, parts.next()?);
    (!owner.is_empty() && !repo.is_empty() && parts.next().is_none())
        .then(|| format!("{}/{}", owner, repo))
}

pub fn new_project(path: &str) -> Result<Project, String> {
    let path = path.trim();
    if path.is_empty() {
        return Err("Informe a pasta do projeto.".to_string());
    }
    let dir = PathBuf::from(path);
    if !dir.is_dir() {
        return Err(format!("A pasta não existe: {}", path));
    }
    let dir = dir.canonicalize().unwrap_or(dir);
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string());
    let github_repo = git(&dir, &["remote", "get-url", "origin"])
        .as_deref()
        .and_then(github_repo_from_remote);
    Ok(Project {
        id: uuid::Uuid::new_v4().to_string(),
        name,
        path: strip_verbatim(&dir),
        github_repo,
        added_at: now(),
    })
}

/// No Windows, `canonicalize` devolve `\\?\C:\...`; mostramos o caminho normal.
fn strip_verbatim(path: &Path) -> String {
    let s = path.to_string_lossy().to_string();
    s.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(s)
}

pub fn view(project: &Project) -> ProjectView {
    let dir = Path::new(&project.path);
    let exists = dir.is_dir();
    let is_git = exists && git(dir, &["rev-parse", "--is-inside-work-tree"]).is_some();
    let (branch, head, last_commit, changed_files, remote) = if is_git {
        (
            git(dir, &["rev-parse", "--abbrev-ref", "HEAD"]),
            git(dir, &["rev-parse", "--short=10", "HEAD"]),
            git(dir, &["log", "-1", "--format=%s (%cr)"]),
            git(dir, &["--no-optional-locks", "status", "--porcelain"])
                .map(|s| s.lines().count())
                .or(Some(0)),
            git(dir, &["remote", "get-url", "origin"]).map(|u| redact_remote(&u)),
        )
    } else {
        (None, None, None, None, None)
    };
    ProjectView {
        project: project.clone(),
        exists,
        is_git,
        branch,
        head,
        last_commit,
        changed_files,
        remote,
    }
}

/// Procura repositórios git até dois níveis abaixo de `root`.
pub fn scan(root: &str) -> Result<Vec<ScanHit>, String> {
    let root = PathBuf::from(root.trim());
    if !root.is_dir() {
        return Err(format!("A pasta não existe: {}", root.display()));
    }
    let mut hits = Vec::new();
    let mut stack = vec![(root, 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        if hits.len() >= SCAN_MAX_RESULTS {
            break;
        }
        if dir.join(".git").exists() {
            hits.push(ScanHit {
                name: dir
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default(),
                path: strip_verbatim(&dir),
                remote: git(&dir, &["remote", "get-url", "origin"]).map(|u| redact_remote(&u)),
            });
            continue;
        }
        if depth >= 2 {
            continue;
        }
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                let hidden = entry.file_name().to_string_lossy().starts_with('.');
                let heavy = matches!(
                    entry.file_name().to_string_lossy().as_ref(),
                    "node_modules" | "target" | "AppData" | "Library"
                );
                if p.is_dir() && !hidden && !heavy {
                    stack.push((p, depth + 1));
                }
            }
        }
    }
    hits.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(hits)
}

fn read_capped(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut out: String = text.chars().take(CONTEXT_FILE_MAX_CHARS).collect();
    if text.chars().count() > CONTEXT_FILE_MAX_CHARS {
        out.push_str("\n[...]");
    }
    Some(out)
}

/// Texto curto que descreve o projeto para o modelo (sem segredos: só nomes de
/// arquivos de primeiro nível e trechos de README/AGENTS/CLAUDE).
pub fn context(project: &Project) -> String {
    let v = view(project);
    let dir = Path::new(&project.path);
    let mut out = format!("Projeto: {}\nPasta: {}\n", project.name, project.path);
    if let Some(repo) = &project.github_repo {
        out.push_str(&format!("GitHub: {}\n", repo));
    }
    if let (Some(b), Some(h)) = (&v.branch, &v.head) {
        out.push_str(&format!("Branch: {} @ {}\n", b, h));
    }
    if let Some(n) = v.changed_files {
        out.push_str(&format!("Arquivos alterados não commitados: {}\n", n));
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        let mut names: Vec<String> = entries
            .flatten()
            .map(|e| {
                let n = e.file_name().to_string_lossy().to_string();
                if e.path().is_dir() {
                    format!("{}/", n)
                } else {
                    n
                }
            })
            .filter(|n| n != ".git/" && !n.starts_with(".env"))
            .collect();
        names.sort();
        names.truncate(CONTEXT_MAX_ENTRIES);
        out.push_str(&format!("Raiz: {}\n", names.join(", ")));
    }
    for file in ["AGENTS.md", "CLAUDE.md", "README.md"] {
        if let Some(text) = read_capped(&dir.join(file)) {
            out.push_str(&format!("\n--- {} ---\n{}\n", file, text));
        }
    }
    out
}
