//! Pilot acceptance scenarios (plan §9 items 1–4) driven through the real `dispatch` entry
//! point, a throwaway Git repository and a scripted test executor. No real CLI account is used.
use super::*;
use std::process::Command;
use std::time::Instant;

const VERIFY: &str = r#"test "$(cat value.txt)" = 2 && echo "valor=$(cat value.txt)" > "$ORQ_EVIDENCE_DIR/result.txt""#;

/// Attempt 1 writes a wrong value but claims success; attempt 2 writes the right value and then
/// leaves an uncommitted change that would break the test if verification used the worktree.
const EXECUTOR: &str = r#"
set -e
if [ "$ORQ_ATTEMPT" = 1 ]; then v=3; else v=2; fi
echo $v > value.txt
git add value.txt
git -c user.name=executor -c user.email=executor@local commit -qm "tentativa $ORQ_ATTEMPT"
if [ "$ORQ_ATTEMPT" != 1 ]; then echo 9 > value.txt; fi
printf '{"summary":"valor ajustado para %s","claimedStatus":"passed"}' $v > "$ORQ_HANDOFF"
"#;

fn sh(dir: &Path, script: &str) {
    let ok = Command::new("sh")
        .arg("-c")
        .arg(script)
        .current_dir(dir)
        .env_remove("GIT_DIR")
        .status()
        .unwrap()
        .success();
    assert!(ok, "falhou: {script}");
}

fn fixture() -> (tempfile::TempDir, PathBuf, Arc<Orchestrator>) {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    sh(
        &repo,
        "git init -q -b main && echo 1 > value.txt && git add . && \
         git -c user.name=t -c user.email=t@local commit -qm base",
    );
    let orch = Orchestrator::open(dir.path().join("orq")).unwrap();
    (dir, repo, orch)
}

fn call(orch: &Arc<Orchestrator>, payload: Value) -> Value {
    orch.dispatch(payload.clone())
        .unwrap_or_else(|e| panic!("{payload} -> {e}"))
}

fn wait_stage(orch: &Arc<Orchestrator>, task: &str, stage: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let view = call(orch, json!({"action": "get_task", "taskId": task}));
        if view["stage"] == stage {
            return view;
        }
        assert!(
            Instant::now() < deadline,
            "tempo esgotado esperando {stage}; etapa atual {}: {}",
            view["stage"],
            view["lastReason"]
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn transitions(orch: &Arc<Orchestrator>, task: &str) -> usize {
    orch.lock_state()
        .events
        .iter()
        .filter(|e| e.task_id == task)
        .count()
}

#[test]
fn pilot_flow_failure_fix_clean_checkout_new_sha_and_idempotent_confirmation() {
    let (_dir, repo, orch) = fixture();
    let project = call(
        &orch,
        json!({"action": "create_project", "name": "Piloto", "repoPath": repo,
               "baseRef": "main", "verifyCommand": VERIFY, "executorCommand": EXECUTOR}),
    );
    let base = git::head(&repo).unwrap();
    let task = call(
        &orch,
        json!({"action": "create_task", "projectId": project["id"], "title": "Ajustar valor"}),
    );
    let id = task["id"].as_str().unwrap().to_string();
    assert_eq!(task["stage"], "queued");
    assert_eq!(task["nextActions"][0]["action"], "start");

    // Start twice: one transition, worktree bound to branch and verified base SHA.
    let started = call(&orch, json!({"action": "start", "taskId": id}));
    let again = call(&orch, json!({"action": "start", "taskId": id}));
    assert_eq!(again["duplicate"], true);
    assert_eq!(started["worktree"]["baseSha"], base);
    assert_eq!(started["worktree"]["branch"], format!("orq/{id}"));
    let wt = PathBuf::from(started["worktree"]["path"].as_str().unwrap());

    // Attempt 1: implementer claims success, measured check fails → back to correction.
    let fixing = wait_stage(&orch, &id, "fixing");
    let d1 = &fixing["currentDelivery"];
    assert_eq!(d1["claimedStatus"], "passed");
    assert_eq!(d1["check"]["status"], "failed");
    assert_eq!(d1["check"]["exitCode"], 1);
    assert_eq!(d1["check"]["testedSha"], d1["headSha"]);
    assert_eq!(fixing["attempt"], 1);
    assert!(fixing["waitingReason"]
        .as_str()
        .unwrap()
        .contains("Teste falhou"));
    // An approval of a failed SHA is impossible.
    assert!(orch
        .dispatch(
            json!({"action": "decide", "taskId": id, "sha": d1["headSha"],
                         "choice": "approve", "actor": "revisor"})
        )
        .is_err());

    // Retry confirmed twice for the same attempt → single new attempt.
    call(
        &orch,
        json!({"action": "retry", "taskId": id, "attempt": 1}),
    );
    let dup = call(
        &orch,
        json!({"action": "retry", "taskId": id, "attempt": 1}),
    );
    assert_eq!(dup["duplicate"], true);

    // Attempt 2 commits value 2 and leaves `9` uncommitted in the worktree.
    let review = wait_stage(&orch, &id, "in_review");
    assert_eq!(review["attempt"], 2);
    let d2 = review["currentDelivery"].clone();
    let sha2 = d2["headSha"].as_str().unwrap().to_string();
    assert_eq!(d2["check"]["status"], "passed");
    assert_eq!(d2["check"]["testedSha"], sha2.as_str());
    assert_eq!(
        std::fs::read_to_string(wt.join("value.txt"))
            .unwrap()
            .trim(),
        "9"
    );
    assert_eq!(review["worktreeDirty"], true);
    assert!(d2["pending"][0]
        .as_str()
        .unwrap()
        .contains("não commitadas"));
    assert!(review["diff"].as_str().unwrap().contains("+2"));
    assert_eq!(d2["changedFiles"], json!(["value.txt"]));
    // Exclusive checkout removed; evidence kept.
    assert!(!Path::new(d2["check"]["checkoutPath"].as_str().unwrap()).exists());
    let evidence = orch
        .evidence_dir(&id)
        .join("checks")
        .join(d2["id"].as_str().unwrap());
    assert_eq!(
        std::fs::read_to_string(evidence.join("result.txt"))
            .unwrap()
            .trim(),
        "valor=2"
    );

    // Same approval confirmed twice (and concurrently) → one decision, one transition.
    let before = transitions(&orch, &id);
    let approve = json!({"action": "decide", "taskId": id, "sha": sha2,
                         "choice": "approve", "actor": "revisor"});
    let handles: Vec<_> = (0..3)
        .map(|_| {
            let (o, p) = (orch.clone(), approve.clone());
            std::thread::spawn(move || o.dispatch(p).unwrap())
        })
        .collect();
    let results: Vec<Value> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(
        results.iter().filter(|r| r["duplicate"] == false).count(),
        1
    );
    assert_eq!(transitions(&orch, &id) - before, 1);
    let ready = call(&orch, json!({"action": "get_task", "taskId": id}));
    assert_eq!(ready["stage"], "ready");
    assert_eq!(ready["approvedSha"], sha2.as_str());

    // The commit changes after approval: integration of the old SHA is refused.
    sh(
        &wt,
        "git checkout -q -- value.txt && echo nota > NOTA.md && git add NOTA.md && \
         git -c user.name=t -c user.email=t@local commit -qm extra",
    );
    let sha3 = git::head(&wt).unwrap();
    let err = orch
        .dispatch(json!({"action": "integrate", "taskId": id, "sha": sha2, "actor": "integrador"}))
        .unwrap_err();
    assert!(err.contains("nova entrega"), "{err}");

    // New delivery → new check → previous approval does not carry over.
    call(
        &orch,
        json!({"action": "deliver", "taskId": id, "summary": "nota adicionada"}),
    );
    let review3 = wait_stage(&orch, &id, "in_review");
    assert_eq!(
        review3["currentDelivery"]["check"]["testedSha"],
        sha3.as_str()
    );
    assert!(review3["approvedSha"].is_null());
    assert!(orch
        .dispatch(json!({"action": "integrate", "taskId": id, "sha": sha3, "actor": "integrador"}))
        .is_err());
    // Re-delivering the same SHA is refused (no duplicate verification).
    assert!(orch
        .dispatch(json!({"action": "deliver", "taskId": id}))
        .is_err());

    call(
        &orch,
        json!({"action": "decide", "taskId": id, "sha": sha3,
                       "choice": "approve", "actor": "revisor"}),
    );
    let integrate =
        json!({"action": "integrate", "taskId": id, "sha": sha3, "actor": "integrador"});
    let first = call(&orch, integrate.clone());
    let second = call(&orch, integrate);
    assert_eq!(first["duplicate"], false);
    assert_eq!(second["duplicate"], true);
    let done = call(&orch, json!({"action": "get_task", "taskId": id}));
    assert_eq!(done["stage"], "integrated");
    let decisions = done["decisions"].as_array().unwrap();
    assert_eq!(decisions.len(), 3); // approve sha2, approve sha3, integrate sha3
    assert_eq!(decisions[2]["sha"], sha3.as_str());

    // Every transition is recorded once and the state survives a reopen.
    let stages: Vec<String> = done["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["to"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        stages,
        [
            "queued",
            "running",
            "verifying",
            "fixing",
            "running",
            "verifying",
            "in_review",
            "ready",
            "verifying",
            "in_review",
            "ready",
            "integrated"
        ]
    );
    let root = orch.root.clone();
    drop(orch);
    let reopened = Orchestrator::open(root).unwrap();
    let view = call(&reopened, json!({"action": "get_task", "taskId": id}));
    assert_eq!(view["stage"], "integrated");
}

#[test]
fn two_tasks_get_separate_worktrees_and_restart_marks_runs_uncertain() {
    let (_dir, repo, orch) = fixture();
    let project = call(
        &orch,
        json!({"action": "create_project", "name": "Externo", "repoPath": repo,
               "verifyCommand": "sleep 3"}),
    );
    let mk = |title: &str| {
        let t = call(
            &orch,
            json!({"action": "create_task", "projectId": project["id"], "title": title}),
        );
        t["id"].as_str().unwrap().to_string()
    };
    let (a, b) = (mk("A"), mk("B"));
    let wa = call(&orch, json!({"action": "start", "taskId": a}));
    let wb = call(&orch, json!({"action": "start", "taskId": b}));
    assert_eq!(wa["executor"], "external");
    assert_eq!(wa["nextActions"][0]["action"], "deliver");
    assert_ne!(wa["worktree"]["path"], wb["worktree"]["path"]);
    assert_ne!(wa["worktree"]["branch"], wb["worktree"]["branch"]);

    // Nothing committed yet → delivery refused.
    assert!(orch
        .dispatch(json!({"action": "deliver", "taskId": a}))
        .is_err());
    let wt_a = PathBuf::from(wa["worktree"]["path"].as_str().unwrap());
    sh(
        &wt_a,
        "echo a > a.txt && git add a.txt && git -c user.name=t -c user.email=t@local commit -qm a",
    );
    call(&orch, json!({"action": "deliver", "taskId": a}));
    let view_a = wait_stage(&orch, &a, "verifying");
    assert_eq!(view_a["currentDelivery"]["changedFiles"], json!(["a.txt"]));

    // Simulated restart while the check is running: the link becomes uncertain.
    let root = orch.root.clone();
    let reopened = Orchestrator::open(root).unwrap();
    let after = call(&reopened, json!({"action": "get_task", "taskId": a}));
    assert_eq!(after["stage"], "uncertain");
    assert_eq!(after["currentDelivery"]["check"]["status"], "error");
    let after_b = call(&reopened, json!({"action": "get_task", "taskId": b}));
    assert_eq!(after_b["stage"], "running"); // external executor: nothing was lost
}
