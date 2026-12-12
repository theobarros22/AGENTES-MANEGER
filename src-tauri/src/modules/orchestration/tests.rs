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

/// Each candidate writes its own value; "Agente B" writes a wrong one and claims success.
const CANDIDATE_EXECUTOR: &str = r#"
set -e
case "$ORQ_CANDIDATE" in "Agente B") v=3 ;; *) v=2 ;; esac
echo $v > value.txt
echo "$ORQ_CANDIDATE" > autor.txt
git add value.txt autor.txt
git -c user.name=executor -c user.email=executor@local commit -qm "$ORQ_CANDIDATE"
printf '{"summary":"%s escreveu %s","claimedStatus":"passed"}' "$ORQ_CANDIDATE" $v > "$ORQ_HANDOFF"
"#;

#[test]
fn compare_agents_verifies_each_sha_and_binds_winner_to_tested_sha() {
    let (_dir, repo, orch) = fixture();
    let base = git::head(&repo).unwrap();
    let project = call(
        &orch,
        json!({"action": "create_project", "name": "Comparar", "repoPath": repo,
               "baseRef": "main", "verifyCommand": VERIFY, "executorCommand": CANDIDATE_EXECUTOR}),
    );
    let pid = project["id"].clone();
    let cand = |n: usize| -> Vec<Value> {
        (0..n)
            .map(|i| json!({"label": format!("Agente {}", (b'A' + i as u8) as char)}))
            .collect()
    };
    // Only 2 to 4 candidates, with distinct names.
    for n in [1, 5] {
        assert!(orch
            .dispatch(json!({"action": "create_comparison", "projectId": pid,
                             "title": "x", "candidates": cand(n)}))
            .is_err());
    }
    assert!(orch
        .dispatch(
            json!({"action": "create_comparison", "projectId": pid, "title": "x",
                         "candidates": [{"label": "Igual"}, {"label": "igual"}]})
        )
        .is_err());

    // Agente C overrides the executor with an external one (delivers by hand).
    let mut candidates = cand(3);
    candidates[2]["executorCommand"] = json!("external");
    let created = call(
        &orch,
        json!({"action": "create_comparison", "projectId": pid, "title": "Ajustar valor",
               "brief": "valor deve ser 2", "candidates": candidates, "start": true}),
    );
    let cmp = created["id"].as_str().unwrap().to_string();
    let c = created["candidates"].as_array().unwrap().clone();
    assert_eq!(c.len(), 3);
    let ids: Vec<String> = c.iter().map(|t| t["id"].as_str().unwrap().into()).collect();
    for t in &c {
        assert_eq!(t["comparisonId"], cmp.as_str());
        assert_eq!(t["worktree"]["baseSha"], base.as_str());
    }
    let paths: std::collections::BTreeSet<_> = c
        .iter()
        .map(|t| t["worktree"]["path"].to_string())
        .collect();
    assert_eq!(paths.len(), 3, "cada agente na sua worktree");
    assert_eq!(c[2]["executor"], "external");

    // Starting again is harmless.
    call(
        &orch,
        json!({"action": "start_comparison", "comparisonId": cmp}),
    );

    let a = wait_stage(&orch, &ids[0], "in_review");
    let b = wait_stage(&orch, &ids[1], "fixing");
    assert_eq!(b["currentDelivery"]["claimedStatus"], "passed");
    assert_eq!(b["currentDelivery"]["check"]["status"], "failed");
    let sha_a = a["currentDelivery"]["headSha"]
        .as_str()
        .unwrap()
        .to_string();
    let sha_b = b["currentDelivery"]["headSha"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(a["nextActions"][0]["action"], "pick_winner");

    // External candidate C commits value 2 and delivers.
    let wt_c = PathBuf::from(c[2]["worktree"]["path"].as_str().unwrap());
    sh(
        &wt_c,
        "echo 2 > value.txt && echo c > c.txt && git add . && \
         git -c user.name=t -c user.email=t@local commit -qm c",
    );
    call(
        &orch,
        json!({"action": "deliver", "taskId": ids[2], "summary": "manual"}),
    );
    let cv = wait_stage(&orch, &ids[2], "in_review");
    let sha_c = cv["currentDelivery"]["headSha"]
        .as_str()
        .unwrap()
        .to_string();

    let view = call(
        &orch,
        json!({"action": "get_comparison", "comparisonId": cmp}),
    );
    assert_eq!(view["status"], "awaiting_choice");
    let eligible: Vec<bool> = view["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["eligible"].as_bool().unwrap())
        .collect();
    assert_eq!(eligible, [true, false, true]);
    assert_eq!(view["candidates"][0]["metrics"]["filesChanged"], 2);
    assert!(view["candidates"][0]["diff"]
        .as_str()
        .unwrap()
        .contains("+2"));
    let shared: Vec<&str> = view["sharedFiles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["file"].as_str().unwrap())
        .collect();
    assert!(shared.contains(&"value.txt"));

    // The failed candidate cannot win; candidates cannot be approved outside the comparison.
    let pick = |task: &str, sha: &str| {
        json!({"action": "pick_winner", "comparisonId": cmp, "taskId": task,
               "sha": sha, "actor": "revisora"})
    };
    assert!(orch.dispatch(pick(&ids[1], &sha_b)).is_err());
    let err = orch
        .dispatch(json!({"action": "decide", "taskId": ids[0], "sha": sha_a,
                         "choice": "approve", "actor": "revisora"}))
        .unwrap_err();
    assert!(err.contains("vencedor"), "{err}");
    // Wrong SHA for the candidate is refused.
    assert!(orch.dispatch(pick(&ids[0], &sha_c)).is_err());

    // Winner chosen three times concurrently → one decision, others discarded once.
    let handles: Vec<_> = (0..3)
        .map(|_| {
            let (o, p) = (orch.clone(), pick(&ids[0], &sha_a));
            std::thread::spawn(move || o.dispatch(p).unwrap())
        })
        .collect();
    let results: Vec<Value> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(
        results.iter().filter(|r| r["duplicate"] == false).count(),
        1
    );

    let view = call(
        &orch,
        json!({"action": "get_comparison", "comparisonId": cmp}),
    );
    assert_eq!(view["status"], "winner_chosen");
    assert_eq!(view["winner"]["sha"], sha_a.as_str());
    assert_eq!(view["winner"]["candidateLabel"], "Agente A");
    let stages: Vec<&str> = view["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["stage"].as_str().unwrap())
        .collect();
    assert_eq!(stages, ["ready", "discarded", "discarded"]);
    assert_eq!(view["candidates"][0]["approvedSha"], sha_a.as_str());
    for loser in &ids[1..] {
        let discards = orch
            .lock_state()
            .events
            .iter()
            .filter(|e| &e.task_id == loser && e.to == Stage::Discarded)
            .count();
        assert_eq!(discards, 1);
    }
    // A second winner is refused, and a discarded candidate cannot deliver or retry.
    assert!(orch.dispatch(pick(&ids[2], &sha_c)).is_err());
    assert!(orch
        .dispatch(json!({"action": "deliver", "taskId": ids[2]}))
        .is_err());
    assert!(orch
        .dispatch(json!({"action": "retry", "taskId": ids[1], "attempt": 1}))
        .is_err());

    // Integration stays bound to the tested SHA of the winner.
    call(
        &orch,
        json!({"action": "integrate", "taskId": ids[0], "sha": sha_a, "actor": "integrador"}),
    );
    let view = call(
        &orch,
        json!({"action": "get_comparison", "comparisonId": cmp}),
    );
    assert_eq!(view["status"], "integrated");

    // Everything survives a reopen; `list` carries the comparison summary.
    let root = orch.root.clone();
    drop(orch);
    let reopened = Orchestrator::open(root).unwrap();
    let list = call(&reopened, json!({"action": "list"}));
    assert_eq!(list["comparisons"][0]["status"], "integrated");
    assert_eq!(
        list["comparisons"][0]["candidates"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
}

#[test]
fn winner_that_moves_after_choice_needs_a_new_check_and_choice() {
    let (_dir, repo, orch) = fixture();
    let project = call(
        &orch,
        json!({"action": "create_project", "name": "Mover", "repoPath": repo,
               "verifyCommand": VERIFY}),
    );
    let created = call(
        &orch,
        json!({"action": "create_comparison", "projectId": project["id"], "title": "T",
               "candidates": [{"label": "A"}, {"label": "B"}], "start": true}),
    );
    let cmp = created["id"].as_str().unwrap().to_string();
    let id = created["candidates"][0]["id"].as_str().unwrap().to_string();
    let wt = PathBuf::from(
        created["candidates"][0]["worktree"]["path"]
            .as_str()
            .unwrap(),
    );
    let commit = |msg: &str| {
        sh(
            &wt,
            &format!(
                "echo 2 > value.txt && echo {msg} >> notas.txt && git add . && \
                 git -c user.name=t -c user.email=t@local commit -qm {msg}"
            ),
        )
    };
    commit("um");
    call(&orch, json!({"action": "deliver", "taskId": id}));
    let first = wait_stage(&orch, &id, "in_review")["currentDelivery"]["headSha"]
        .as_str()
        .unwrap()
        .to_string();
    commit("dois");
    // The branch moved: choosing the old SHA is refused.
    let pick = |sha: &str| json!({"action": "pick_winner", "comparisonId": cmp, "taskId": id, "sha": sha, "actor": "r"});
    assert!(orch.dispatch(pick(&first)).unwrap_err().contains("avançou"));
    call(&orch, json!({"action": "deliver", "taskId": id}));
    let second = wait_stage(&orch, &id, "in_review")["currentDelivery"]["headSha"]
        .as_str()
        .unwrap()
        .to_string();
    call(&orch, pick(&second));
    // A new delivery after the choice invalidates it for the comparison.
    commit("tres");
    call(&orch, json!({"action": "deliver", "taskId": id}));
    let third = wait_stage(&orch, &id, "in_review")["currentDelivery"]["headSha"]
        .as_str()
        .unwrap()
        .to_string();
    let view = call(
        &orch,
        json!({"action": "get_comparison", "comparisonId": cmp}),
    );
    assert_eq!(view["status"], "winner_changed");
    assert!(view["candidates"][0]["approvedSha"].is_null());
    assert!(orch
        .dispatch(json!({"action": "integrate", "taskId": id, "sha": second, "actor": "i"}))
        .is_err());
    // Same winner may be chosen again for the newly verified SHA.
    call(&orch, pick(&third));
    let view = call(
        &orch,
        json!({"action": "get_comparison", "comparisonId": cmp}),
    );
    assert_eq!(view["status"], "winner_chosen");
    assert_eq!(view["winner"]["sha"], third.as_str());
}

/// Native executor (PR #5 supervisor) with a fake bridge: the quota stop never switches
/// accounts, and a completed run is committed by the supervisor and verified like any delivery.
#[test]
fn native_executor_commits_agent_edits_and_stops_on_quota() {
    use std::sync::atomic::{AtomicU32, Ordering};
    let (_dir, repo, orch) = fixture();
    let runs = Arc::new(AtomicU32::new(0));
    let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
    let (r, s) = (runs.clone(), seen.clone());
    let bridge: native::Bridge = Arc::new(move |p: Value| {
        s.lock().unwrap().push(p.clone());
        match p["action"].as_str().unwrap() {
            "run" => {
                let n = r.fetch_add(1, Ordering::SeqCst) + 1;
                if n == 2 {
                    let cwd = PathBuf::from(p["cwd"].as_str().unwrap());
                    std::fs::write(cwd.join("value.txt"), "2\n").unwrap();
                }
                Ok(json!({"id": format!("job{n}")}))
            }
            "snapshot" => Ok(
                json!({"profiles": [{"id": "p1", "provider": "claude", "label": "A", "enabled": true}]}),
            ),
            "job" => {
                let quota = p["id"] == "job1";
                Ok(json!({"status": if quota { "quota" } else { "completed" },
                          "output": "[status] Conta: X\n[output] valor ajustado para 2\n"}))
            }
            other => Ok(json!({"ignored": other})),
        }
    });
    *native::TEST_BRIDGE.lock().unwrap() = Some((bridge, Duration::from_millis(10)));

    let project = call(
        &orch,
        json!({"action": "create_project", "name": "Nativo", "repoPath": repo, "baseRef": "main",
               "verifyCommand": VERIFY, "executorCommand": "native:claude:sonnet"}),
    );
    let task = call(
        &orch,
        json!({"action": "create_task", "projectId": project["id"], "title": "Ajustar valor",
               "brief": "Troque o valor de value.txt para 2"}),
    );
    let id = task["id"].as_str().unwrap().to_string();
    call(&orch, json!({"action": "start", "taskId": id}));

    let paused = wait_stage(&orch, &id, "quota_paused");
    assert!(paused["lastReason"]
        .as_str()
        .unwrap()
        .starts_with(native::QUOTA_MARK));
    assert_eq!(
        runs.load(Ordering::SeqCst),
        1,
        "quota must not start another run"
    );

    // Manual resume by the user; the same attempt continues.
    call(&orch, json!({"action": "resume_quota", "taskId": id}));
    let review = wait_stage(&orch, &id, "in_review");
    let d = &review["currentDelivery"];
    assert_eq!(d["check"]["status"], "passed");
    assert_eq!(d["claimedStatus"], "done");
    assert_eq!(d["summary"], "valor ajustado para 2");
    let wt = PathBuf::from(review["worktree"]["path"].as_str().unwrap());
    assert_eq!(
        git::git(&wt, &["log", "-1", "--format=%an"]).unwrap(),
        "Agente claude"
    );

    let calls = seen.lock().unwrap().clone();
    let run = calls.iter().find(|c| c["action"] == "run").unwrap();
    assert_eq!(run["provider"], "claude");
    assert_eq!(run["model"], "sonnet");
    assert_eq!(run["edits"], true);
    assert!(run["prompt"].as_str().unwrap().contains("NÃO faça commit"));
    let second = calls
        .iter()
        .filter(|c| c["action"] == "run")
        .nth(1)
        .unwrap();
    assert!(second["prompt"]
        .as_str()
        .unwrap()
        .contains("retoma um trabalho pausado"));
    assert_eq!(review["attempt"], 1, "a pausa por cota não gasta tentativa");
    *native::TEST_BRIDGE.lock().unwrap() = None;
}

#[test]
fn native_executor_spec_is_validated() {
    assert!(native::parse("claude:sonnet").is_ok());
    assert!(native::parse("codex:gpt-5.1-codex").is_ok());
    assert!(native::parse("gemini:x").is_err());
    assert!(native::parse("claude:").is_err());
    assert!(native::parse("claude:-rf").is_err());
    let (_dir, repo, orch) = fixture();
    let p = call(
        &orch,
        json!({"action": "create_project", "name": "N", "repoPath": repo, "verifyCommand": "true",
               "executorCommand": "native:foo:bar"}),
    );
    assert!(orch
        .dispatch(json!({"action": "create_task", "projectId": p["id"], "title": "t"}))
        .is_err());
}

// ----- Equipes ----------------------------------------------------------------------------

const TEAM_DEV: &str = r#"
set -e
if [ "$ORQ_ATTEMPT" = 1 ]; then
  echo v1 > value.txt
else
  case "$ORQ_FEEDBACK" in *"use v2"*) ;; *) echo "sem retorno do revisor: $ORQ_FEEDBACK"; exit 3;; esac
  case "$ORQ_ANSWERS" in
    *"R: b"*) echo v2-b > value.txt ;;
    *) printf '{"question":"Qual sufixo?","options":["a","b"]}' > "$ORQ_HANDOFF"; exit 0 ;;
  esac
fi
git add value.txt
git -c user.name=dev -c user.email=dev@local commit -qm "dev $ORQ_ATTEMPT"
printf '{"summary":"valor %s","claimedStatus":"done"}' "$(cat value.txt)" > "$ORQ_HANDOFF"
"#;

const TEAM_REVIEWER: &str = r#"
if grep -q v1 value.txt; then
  printf '{"verdict":"request_changes","notes":"use v2"}' > "$ORQ_VERDICT"
else
  printf '{"verdict":"approve","notes":"ok"}' > "$ORQ_VERDICT"
fi
"#;

const TEAM_QA: &str = r#"
case "$ORQ_ANSWERS" in
  *"R: sim"*) grep -q v2 value.txt ;;
  *) printf '{"verdict":"ask_user","question":"Publicar?","options":["sim","nao"]}' > "$ORQ_VERDICT" ;;
esac
"#;

fn wait_team(orch: &Arc<Orchestrator>, team: &str, stage: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let view = call(orch, json!({"action": "get_team", "teamId": team}));
        if view["stage"] == stage {
            return view;
        }
        assert!(
            Instant::now() < deadline,
            "tempo esgotado esperando {stage}; etapa {} ({}): {}",
            view["stage"],
            view["holder"],
            view["task"]["lastReason"]
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn team_hands_work_between_roles_asks_user_and_binds_approval_to_sha() {
    let (_dir, repo, orch) = fixture();
    let project = call(
        &orch,
        json!({"action": "create_project", "name": "Equipe", "repoPath": repo,
               "baseRef": "main", "verifyCommand": "test -s value.txt"}),
    );
    // Validation: first role must be the implementer; reviewers need an executor.
    assert!(orch
        .dispatch(json!({"action": "create_team", "projectId": project["id"], "title": "x",
            "roles": [{"role": "reviewer", "executorCommand": "true"}, {"role": "qa", "executorCommand": "true"}]}))
        .is_err());
    assert!(orch
        .dispatch(
            json!({"action": "create_team", "projectId": project["id"], "title": "x",
            "roles": [{"role": "dev", "executorCommand": "true"}, {"role": "reviewer"}]})
        )
        .is_err());

    let team = call(
        &orch,
        json!({"action": "create_team", "projectId": project["id"], "title": "Valor v2",
        "brief": "Trocar o valor", "start": true,
        "roles": [
          {"role": "dev", "executorCommand": TEAM_DEV},
          {"role": "reviewer", "executorCommand": TEAM_REVIEWER},
          {"role": "qa", "label": "QA", "executorCommand": TEAM_QA}
        ]}),
    );
    let team_id = team["id"].as_str().unwrap().to_string();
    let task_id = team["taskId"].as_str().unwrap().to_string();
    assert_eq!(team["roles"][1]["label"], "Revisor");

    // Attempt 1 passes the check, the reviewer requests changes and the work goes back to the
    // implementer by itself. Attempt 2 stops to ask the user (ask_user card).
    let asked = wait_team(&orch, &team_id, "waiting_user");
    assert_eq!(asked["attempt"], 2);
    let reviewer_runs: Vec<&Value> = asked["runs"].as_array().unwrap().iter().collect();
    assert_eq!(reviewer_runs[0]["status"], "requested_changes");
    assert_eq!(reviewer_runs[0]["notes"], "use v2");
    let list = call(&orch, json!({"action": "list"}));
    let q = &list["questions"][0];
    assert_eq!(q["question"], "Qual sufixo?");
    assert_eq!(q["askedBy"], "Implementador");
    assert_eq!(q["teamId"], team_id.as_str());
    let qid = q["id"].as_str().unwrap().to_string();

    // Answering twice is idempotent; a different answer is refused.
    call(
        &orch,
        json!({"action": "answer_question", "taskId": task_id, "questionId": qid, "answer": "b"}),
    );
    let dup = call(
        &orch,
        json!({"action": "answer_question", "taskId": task_id, "questionId": qid, "answer": "b"}),
    );
    assert_eq!(dup["duplicate"], true);
    assert!(orch
        .dispatch(json!({"action": "answer_question", "taskId": task_id, "questionId": qid, "answer": "a"}))
        .is_err());

    // Same attempt resumes with the answer, reviewer approves, QA asks before testing.
    let qa_asks = wait_team(&orch, &team_id, "waiting_user");
    let sha = qa_asks["headSha"].as_str().unwrap().to_string();
    assert_eq!(qa_asks["attempt"], 2);
    assert_eq!(qa_asks["pipeline"][1]["status"], "approved");
    assert_eq!(qa_asks["pipeline"][2]["status"], "asked_user");
    let open = &qa_asks["task"]["questions"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(open["askedBy"], "QA");
    assert_eq!(open["sha"], sha.as_str());
    // The user's final approval is impossible while a role has not approved the SHA.
    assert!(orch
        .dispatch(json!({"action": "decide", "taskId": task_id, "sha": sha, "choice": "approve", "actor": "eu"}))
        .is_err());
    call(
        &orch,
        json!({"action": "answer_question", "taskId": task_id, "questionId": open["id"], "answer": "sim"}),
    );

    let review = wait_team(&orch, &team_id, "in_review");
    assert_eq!(review["status"], "awaiting_you");
    assert_eq!(review["headSha"], sha.as_str());
    assert_eq!(
        review["task"]["currentDelivery"]["check"]["testedSha"],
        sha.as_str()
    );
    for role in review["pipeline"].as_array().unwrap().iter().skip(1) {
        assert_eq!(role["status"], "approved", "{role}");
    }
    let approved = call(
        &orch,
        json!({"action": "decide", "taskId": task_id, "sha": sha, "choice": "approve", "actor": "eu"}),
    );
    assert_eq!(approved["task"]["stage"], "ready");
    assert_eq!(approved["task"]["approvedSha"], sha.as_str());
}

#[test]
fn team_role_that_edits_sources_gives_no_verdict_and_can_be_repeated() {
    let (dir, repo, orch) = fixture();
    let marker = dir.path().join("ja-editou");
    // First run edits a versioned file in its checkout (not allowed); the repeat behaves.
    let reviewer = format!(
        r#"if [ ! -f "{m}" ]; then touch "{m}"; echo x >> value.txt; fi; printf '{{"verdict":"approve"}}' > "$ORQ_VERDICT""#,
        m = marker.display()
    );
    let executor =
        "echo 2 > value.txt && git add . && git -c user.name=d -c user.email=d@l commit -qm d";
    let project = call(
        &orch,
        json!({"action": "create_project", "name": "Equipe", "repoPath": repo,
               "baseRef": "main", "verifyCommand": "test -s value.txt", "executorCommand": executor}),
    );
    let team = call(
        &orch,
        json!({"action": "create_team", "projectId": project["id"], "title": "Rev", "start": true,
               "roles": [{"role": "dev"}, {"role": "reviewer", "executorCommand": reviewer}]}),
    );
    let team_id = team["id"].as_str().unwrap().to_string();
    let task_id = team["taskId"].as_str().unwrap().to_string();
    let deadline = Instant::now() + Duration::from_secs(60);
    let errored = loop {
        let v = call(&orch, json!({"action": "get_team", "teamId": team_id}));
        if v["status"] == "role_error" {
            break v;
        }
        assert!(Instant::now() < deadline, "sem erro de papel: {v}");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(errored["pipeline"][1]["status"], "error");
    assert!(errored["runs"][0]["notes"]
        .as_str()
        .unwrap()
        .contains("alterou fontes versionadas"));
    // The implementer worktree and the delivered SHA are untouched by the reviewer.
    let sha = errored["headSha"].as_str().unwrap().to_string();
    let wt = PathBuf::from(errored["task"]["worktree"]["path"].as_str().unwrap());
    assert_eq!(git::head(&wt).unwrap(), sha);
    assert_eq!(
        std::fs::read_to_string(wt.join("value.txt")).unwrap(),
        "2\n"
    );

    call(&orch, json!({"action": "retry_role", "taskId": task_id}));
    let review = wait_team(&orch, &team_id, "in_review");
    assert_eq!(review["pipeline"][1]["status"], "approved");
    assert_eq!(review["runs"].as_array().unwrap().len(), 2);
}

#[test]
fn restart_during_team_review_marks_role_run_as_error() {
    let (_dir, repo, orch) = fixture();
    let executor =
        "echo 2 > value.txt && git add . && git -c user.name=d -c user.email=d@l commit -qm d";
    let project = call(
        &orch,
        json!({"action": "create_project", "name": "Equipe", "repoPath": repo,
               "baseRef": "main", "verifyCommand": "true", "executorCommand": executor}),
    );
    let team = call(
        &orch,
        json!({"action": "create_team", "projectId": project["id"], "title": "Lento", "start": true,
               "roles": [{"role": "dev"}, {"role": "qa", "executorCommand": "sleep 30"}]}),
    );
    let team_id = team["id"].as_str().unwrap().to_string();
    let deadline = Instant::now() + Duration::from_secs(60);
    while call(&orch, json!({"action": "get_team", "teamId": team_id}))["status"] != "reviewing" {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(50));
    }
    let root = orch.root.clone();
    let reopened = Orchestrator::open(root).unwrap();
    let v = call(&reopened, json!({"action": "get_team", "teamId": team_id}));
    assert_eq!(v["stage"], "team_review");
    assert_eq!(v["status"], "role_error");
    assert_eq!(v["runs"][0]["status"], "error");
    assert_eq!(v["task"]["nextActions"][0]["action"], "retry_role");
}

#[test]
fn native_team_dev_asks_user_and_native_reviewer_reads_without_edits() {
    use std::sync::atomic::{AtomicU32, Ordering};
    let (_dir, repo, orch) = fixture();
    let runs = Arc::new(AtomicU32::new(0));
    let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
    let (r, s) = (runs.clone(), seen.clone());
    let bridge: native::Bridge = Arc::new(move |p: Value| {
        s.lock().unwrap().push(p.clone());
        match p["action"].as_str().unwrap() {
            "run" => {
                let n = r.fetch_add(1, Ordering::SeqCst) + 1;
                if n == 2 {
                    let cwd = PathBuf::from(p["cwd"].as_str().unwrap());
                    std::fs::write(cwd.join("value.txt"), "2\n").unwrap();
                }
                Ok(json!({"id": format!("job{n}")}))
            }
            "job" => {
                let output = match p["id"].as_str().unwrap() {
                    "job1" => "[output] Preciso saber antes.\n[output] PERGUNTA: Qual valor?\n[output] OPCOES: 2 | 3\n",
                    "job2" => "[output] valor ajustado\n",
                    _ => "[output] Diff correto.\n[output] VEREDITO: APROVAR\n",
                };
                Ok(json!({"status": "completed", "output": output}))
            }
            other => Ok(json!({"ignored": other})),
        }
    });
    *native::TEST_BRIDGE.lock().unwrap() = Some((bridge, Duration::from_millis(10)));

    let project = call(
        &orch,
        json!({"action": "create_project", "name": "Nativo", "repoPath": repo, "baseRef": "main",
               "verifyCommand": VERIFY}),
    );
    let team = call(
        &orch,
        json!({"action": "create_team", "projectId": project["id"], "title": "Valor",
               "brief": "Troque o valor", "start": true,
               "roles": [{"role": "dev", "executorCommand": "native:claude:sonnet"},
                         {"role": "reviewer", "executorCommand": "native:codex:gpt-5.1-codex"}]}),
    );
    let team_id = team["id"].as_str().unwrap().to_string();
    let task_id = team["taskId"].as_str().unwrap().to_string();
    let asked = wait_team(&orch, &team_id, "waiting_user");
    let q = asked["task"]["questions"][0].clone();
    assert_eq!(q["question"], "Qual valor?");
    assert_eq!(q["options"], json!(["2", "3"]));
    call(
        &orch,
        json!({"action": "answer_question", "taskId": task_id, "questionId": q["id"], "answer": "2"}),
    );
    let review = wait_team(&orch, &team_id, "in_review");
    assert_eq!(review["attempt"], 1, "a pergunta não gasta tentativa");
    assert_eq!(review["pipeline"][1]["status"], "approved");

    let calls = seen.lock().unwrap().clone();
    let run_calls: Vec<&Value> = calls.iter().filter(|c| c["action"] == "run").collect();
    assert_eq!(run_calls.len(), 3);
    assert!(run_calls[0]["prompt"]
        .as_str()
        .unwrap()
        .contains("PERGUNTA:"));
    assert!(run_calls[1]["prompt"].as_str().unwrap().contains("R: 2"));
    assert_eq!(run_calls[2]["provider"], "codex");
    assert_eq!(run_calls[2]["edits"], false);
    let review_prompt = run_calls[2]["prompt"].as_str().unwrap();
    assert!(review_prompt.contains("revisor"));
    assert!(review_prompt.contains("+2"));
    assert_ne!(
        run_calls[2]["cwd"], run_calls[1]["cwd"],
        "revisor usa checkout próprio"
    );
    *native::TEST_BRIDGE.lock().unwrap() = None;
}

// ----- Pausa por cota ------------------------------------------------------------------------

/// Simulated implementer: the first run leaves a partial, uncommitted edit and reports that the
/// account ran out; the resumed run must find that edit, see ORQ_RESUME_MODE and finish.
const QUOTA_EXECUTOR: &str = r#"
set -e
if [ -z "$ORQ_RESUME_MODE" ]; then
  echo metade > parcial.txt
  printf '{"quotaExhausted": true, "service": "simulado", "account": "Conta A", "sessionId": "s-1"}' > "$ORQ_HANDOFF"
  exit 1
fi
test "$(cat parcial.txt)" = metade
echo "$ORQ_RESUME_MODE" > modo.txt
echo 2 > value.txt
rm parcial.txt
git add -A
git -c user.name=executor -c user.email=executor@local commit -qm "retomada $ORQ_ATTEMPT"
printf '{"summary":"terminado depois da pausa"}' > "$ORQ_HANDOFF"
"#;

fn due_now(orch: &Arc<Orchestrator>, task: &str) {
    let mut state = orch.lock_state();
    let idx = Orchestrator::task_idx(&state, task).unwrap();
    for p in state.tasks[idx].quota_pauses.iter_mut() {
        p.next_check_at = 0;
    }
}

#[test]
fn quota_pauses_without_spending_attempt_and_resumes_where_it_stopped() {
    let (dir, repo, orch) = fixture();
    let notices = Arc::new(Mutex::new(Vec::<Value>::new()));
    let n = notices.clone();
    set_notice_hook(Arc::new(move |v: &Value| n.lock().unwrap().push(v.clone())));
    let project = call(
        &orch,
        json!({"action": "create_project", "name": "Cota", "repoPath": repo, "baseRef": "main",
               "verifyCommand": VERIFY, "executorCommand": QUOTA_EXECUTOR, "maxAttempts": 1}),
    );
    let task = call(
        &orch,
        json!({"action": "create_task", "projectId": project["id"], "title": "Tarefa longa"}),
    );
    let id = task["id"].as_str().unwrap().to_string();
    call(&orch, json!({"action": "start", "taskId": id}));
    let paused = wait_stage(&orch, &id, "quota_paused");
    assert_eq!(paused["attempt"], 1);
    assert_eq!(paused["deliveries"].as_array().unwrap().len(), 0);
    assert_eq!(paused["nextActions"][0]["action"], "resume_quota");
    let pause = &paused["quotaPauses"][0];
    assert_eq!(pause["accountLabel"], "Conta A");
    assert_eq!(pause["sessionId"], "s-1");
    assert_eq!(pause["resume"], "running");
    assert_eq!(pause["headSha"], paused["worktree"]["baseSha"]);
    // No renewal time: first automatic check after the configured interval (30 min).
    let wait_ms = pause["nextCheckAt"].as_i64().unwrap() - pause["pausedAt"].as_i64().unwrap();
    assert!((29 * 60_000..=31 * 60_000).contains(&wait_ms), "{wait_ms}");
    let listed = call(&orch, json!({"action": "list"}));
    assert_eq!(listed["quotaPaused"][0]["taskId"], id);
    assert_eq!(listed["notices"][0]["kind"], "quota_paused");

    // Not due yet: nothing happens. Survives a restart.
    assert_eq!(
        call(&orch, json!({"action": "check_quota"}))["resumed"],
        json!([])
    );
    drop(orch);
    let orch = Orchestrator::open(dir.path().join("orq")).unwrap();
    assert_eq!(
        call(&orch, json!({"action": "get_task", "taskId": id}))["stage"],
        "quota_paused"
    );

    // Renewal time passed: resumes alone, same attempt, edits kept, and the max_attempts of 1
    // is not exhausted by the pause.
    due_now(&orch, &id);
    let tick = call(&orch, json!({"action": "check_quota"}));
    assert_eq!(tick["resumed"], json!([id]));
    let review = wait_stage(&orch, &id, "in_review");
    assert_eq!(review["attempt"], 1);
    assert_eq!(review["currentDelivery"]["check"]["status"], "passed");
    let wt = PathBuf::from(review["worktree"]["path"].as_str().unwrap());
    assert_eq!(
        std::fs::read_to_string(wt.join("modo.txt")).unwrap().trim(),
        "same_account"
    );
    assert!(review["quotaPauses"][0]["resumedAt"].is_i64());
    assert_eq!(review["quotaPauses"][0]["resumedBy"], "supervisor");

    // Repeating the resume after it happened changes nothing.
    let again = call(&orch, json!({"action": "resume_quota", "taskId": id}));
    assert_eq!(again["duplicate"], true);

    let kinds: Vec<String> = notices
        .lock()
        .unwrap()
        .iter()
        .filter(|v| v["taskId"] == id)
        .map(|v| v["kind"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(kinds, ["quota_paused", "quota_resumed"]);
    assert!(notices.lock().unwrap()[0]["message"]
        .as_str()
        .unwrap()
        .contains("Retoma sozinha"));
}

#[test]
fn quota_reported_renewal_time_sets_the_automatic_check() {
    let (_dir, repo, orch) = fixture();
    let reset = chrono::Utc::now().timestamp() + 7_200;
    let exec = format!(
        r#"printf '{{"quotaExhausted": true, "service": "simulado", "resetsAt": {reset}}}' > "$ORQ_HANDOFF"; exit 1"#
    );
    let project = call(
        &orch,
        json!({"action": "create_project", "name": "Cota", "repoPath": repo, "baseRef": "main",
               "verifyCommand": VERIFY, "executorCommand": exec}),
    );
    let task = call(
        &orch,
        json!({"action": "create_task", "projectId": project["id"], "title": "T"}),
    );
    let id = task["id"].as_str().unwrap().to_string();
    call(&orch, json!({"action": "start", "taskId": id}));
    let paused = wait_stage(&orch, &id, "quota_paused");
    let p = &paused["quotaPauses"][0];
    assert_eq!(p["resetsAt"], reset * 1000);
    assert_eq!(p["nextCheckAt"], reset * 1000 + 60_000);

    // Resuming hits the limit again: still attempt 1, a second pause with a longer backoff
    // when no renewal time is known.
    call(&orch, json!({"action": "resume_quota", "taskId": id}));
    let paused = wait_stage(&orch, &id, "quota_paused");
    assert_eq!(paused["attempt"], 1);
    assert_eq!(paused["quotaPauses"].as_array().unwrap().len(), 2);
}

/// Native agent: automatic resume only on the account that ran out, continuing its
/// conversation; another active account waits for the user's click.
#[test]
fn native_quota_resumes_only_on_the_same_account() {
    use std::sync::atomic::{AtomicU32, Ordering};
    let (_dir, repo, orch) = fixture();
    let runs = Arc::new(AtomicU32::new(0));
    let active = Arc::new(Mutex::new("prof-a".to_string()));
    let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
    let (r, a, s) = (runs.clone(), active.clone(), seen.clone());
    let bridge: native::Bridge = Arc::new(move |p: Value| {
        s.lock().unwrap().push(p.clone());
        match p["action"].as_str().unwrap() {
            "run" => {
                let n = r.fetch_add(1, Ordering::SeqCst) + 1;
                if n == 3 {
                    let cwd = PathBuf::from(p["cwd"].as_str().unwrap());
                    std::fs::write(cwd.join("value.txt"), "2\n").unwrap();
                }
                Ok(json!({"id": format!("job{n}")}))
            }
            "job" => {
                let id = p["id"].as_str().unwrap();
                if id == "job3" {
                    Ok(json!({"status": "completed", "output": "[output] feito\n"}))
                } else {
                    Ok(
                        json!({"status": "quota", "output": "", "profile_id": "prof-a",
                              "profile_label": "Pessoal", "session_id": "sess-1",
                              "quota_resets_at": 1.0}),
                    )
                }
            }
            "snapshot" => {
                let act = a.lock().unwrap().clone();
                Ok(json!({"profiles": [
                    {"id": "prof-a", "provider": "claude", "label": "Pessoal", "enabled": act == "prof-a"},
                    {"id": "prof-b", "provider": "claude", "label": "Trabalho", "enabled": act == "prof-b"}]}))
            }
            "update" => {
                *a.lock().unwrap() = p["id"].as_str().unwrap().to_string();
                Ok(json!({"saved": true}))
            }
            other => Ok(json!({"ignored": other})),
        }
    });
    *native::TEST_BRIDGE.lock().unwrap() = Some((bridge, Duration::from_millis(10)));
    let project = call(
        &orch,
        json!({"action": "create_project", "name": "Nativo", "repoPath": repo, "baseRef": "main",
               "verifyCommand": VERIFY, "executorCommand": "native:claude:sonnet"}),
    );
    let task = call(
        &orch,
        json!({"action": "create_task", "projectId": project["id"], "title": "Valor"}),
    );
    let id = task["id"].as_str().unwrap().to_string();
    call(&orch, json!({"action": "start", "taskId": id}));
    let paused = wait_stage(&orch, &id, "quota_paused");
    assert_eq!(paused["quotaPauses"][0]["accountId"], "prof-a");
    assert_eq!(paused["quotaPauses"][0]["accountLabel"], "Pessoal");
    assert!(paused["lastReason"]
        .as_str()
        .unwrap()
        .contains("conta Pessoal"));

    // Same account active at renewal: resumes alone and asks to continue the conversation.
    due_now(&orch, &id);
    assert_eq!(
        call(&orch, json!({"action": "check_quota"}))["resumed"],
        json!([id])
    );
    wait_stage(&orch, &id, "quota_paused");

    // The user activated another account in the meantime: no automatic resume there.
    *active.lock().unwrap() = "prof-b".into();
    due_now(&orch, &id);
    let tick = call(&orch, json!({"action": "check_quota"}));
    assert_eq!(tick["waiting"], json!([id]));
    let waiting = call(&orch, json!({"action": "get_task", "taskId": id}));
    assert_eq!(waiting["stage"], "quota_paused");
    assert!(waiting["waitingReason"]
        .as_str()
        .unwrap()
        .contains("Trabalho"));
    assert_eq!(runs.load(Ordering::SeqCst), 2);

    // One click: resume with the account the user picked.
    let resumed = call(
        &orch,
        json!({"action": "resume_quota", "taskId": id, "profileId": "prof-b"}),
    );
    assert!(resumed["task"]["lastReason"]
        .as_str()
        .unwrap()
        .contains("conta Trabalho"));
    let review = wait_stage(&orch, &id, "in_review");
    assert_eq!(review["attempt"], 1);

    let calls = seen.lock().unwrap().clone();
    let run_calls: Vec<&Value> = calls.iter().filter(|c| c["action"] == "run").collect();
    assert!(run_calls[0].get("resumeSession").is_none());
    assert_eq!(run_calls[1]["resumeSession"], "sess-1");
    assert_eq!(run_calls[1]["resumeProfile"], "prof-a");
    assert!(run_calls[2]["prompt"]
        .as_str()
        .unwrap()
        .contains("retoma um trabalho pausado"));
    assert!(calls
        .iter()
        .any(|c| c["action"] == "update" && c["id"] == "prof-b"));
    // Only the user's click activated an account.
    assert_eq!(calls.iter().filter(|c| c["action"] == "update").count(), 1);
    *native::TEST_BRIDGE.lock().unwrap() = None;
}

#[test]
fn api_key_reserve_continues_without_pausing_and_key_is_never_shown() {
    use std::sync::atomic::{AtomicU32, Ordering};
    let (dir, repo, orch) = fixture();
    let runs = Arc::new(AtomicU32::new(0));
    let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
    let (r, s) = (runs.clone(), seen.clone());
    let bridge: native::Bridge = Arc::new(move |p: Value| {
        s.lock().unwrap().push(p.clone());
        match p["action"].as_str().unwrap() {
            "run" => {
                let n = r.fetch_add(1, Ordering::SeqCst) + 1;
                if n == 2 {
                    let cwd = PathBuf::from(p["cwd"].as_str().unwrap());
                    std::fs::write(cwd.join("value.txt"), "2\n").unwrap();
                }
                Ok(json!({"id": format!("job{n}")}))
            }
            "job" if p["id"] == "job1" => Ok(json!({"status": "quota", "output": "",
                "profile_id": "prof-a", "profile_label": "Pessoal"})),
            "job" => Ok(json!({"status": "completed", "output": "[output] feito\n"})),
            other => Ok(json!({"ignored": other})),
        }
    });
    *native::TEST_BRIDGE.lock().unwrap() = Some((bridge, Duration::from_millis(10)));
    let key = "sk-ant-reserva-de-teste-123";
    // The reserve cannot be turned on without a key; the key is never returned.
    assert!(orch
        .dispatch(json!({"action": "set_quota_policy", "service": "claude", "apiReserve": true}))
        .is_err());
    let policy = call(
        &orch,
        json!({"action": "set_quota_policy", "service": "claude", "apiKey": key, "apiReserve": true}),
    );
    assert_eq!(policy["services"]["claude"]["apiReserve"], true);
    assert_eq!(policy["services"]["claude"]["hasKey"], true);
    assert!(!policy.to_string().contains(key));

    let project = call(
        &orch,
        json!({"action": "create_project", "name": "Nativo", "repoPath": repo, "baseRef": "main",
               "verifyCommand": VERIFY, "executorCommand": "native:claude:sonnet"}),
    );
    let task = call(
        &orch,
        json!({"action": "create_task", "projectId": project["id"], "title": "Valor"}),
    );
    let id = task["id"].as_str().unwrap().to_string();
    call(&orch, json!({"action": "start", "taskId": id}));
    let review = wait_stage(&orch, &id, "in_review");
    assert_eq!(review["attempt"], 1);
    assert_eq!(review["quotaPauses"][0]["resumedWith"], "api_key");
    let calls = seen.lock().unwrap().clone();
    let run_calls: Vec<&Value> = calls.iter().filter(|c| c["action"] == "run").collect();
    assert!(run_calls[0].get("apiKey").is_none());
    assert_eq!(run_calls[1]["auth"], "api_key");
    assert_eq!(run_calls[1]["apiKey"], key);
    let listed = call(&orch, json!({"action": "list"}));
    assert_eq!(listed["notices"][0]["kind"], "quota_fallback");
    assert!(!listed.to_string().contains(key));
    let stored = std::fs::read_to_string(dir.path().join("orq/state.json")).unwrap();
    assert!(!stored.contains(key), "a chave fica cifrada no estado");

    // Turning the reserve off goes back to pausing.
    call(
        &orch,
        json!({"action": "set_quota_policy", "service": "claude", "clearKey": true}),
    );
    let policy = call(&orch, json!({"action": "get_quota_policy"}));
    assert_eq!(policy["services"]["claude"]["hasKey"], false);
    *native::TEST_BRIDGE.lock().unwrap() = None;
}

#[test]
fn team_reviewer_out_of_quota_pauses_and_resumes_on_the_same_sha() {
    let (_dir, repo, orch) = fixture();
    let dev = r#"echo 2 > value.txt && git add -A && git -c user.name=d -c user.email=d@l commit -qm dev"#;
    let qa = r#"
if [ -z "$ORQ_RESUME_MODE" ]; then
  printf '{"verdict": "quota_exhausted", "service": "simulado", "account": "QA"}' > "$ORQ_VERDICT"
else
  printf '{"verdict": "approve", "notes": "ok depois da pausa"}' > "$ORQ_VERDICT"
fi
"#;
    let project = call(
        &orch,
        json!({"action": "create_project", "name": "Equipe", "repoPath": repo, "baseRef": "main",
               "verifyCommand": VERIFY}),
    );
    let team = call(
        &orch,
        json!({"action": "create_team", "projectId": project["id"], "title": "Valor",
               "brief": "Troque", "start": true,
               "roles": [{"role": "dev", "executorCommand": dev},
                         {"role": "qa", "executorCommand": qa}]}),
    );
    let team_id = team["id"].as_str().unwrap().to_string();
    let task_id = team["taskId"].as_str().unwrap().to_string();
    let paused = wait_team(&orch, &team_id, "quota_paused");
    assert_eq!(paused["pipeline"][1]["status"], "quota_paused");
    let task = call(&orch, json!({"action": "get_task", "taskId": task_id}));
    let pause = &task["quotaPauses"][0];
    assert_eq!(pause["resume"], "team_review");
    assert_eq!(pause["roleIndex"], 1);
    assert_eq!(pause["sha"], task["currentDelivery"]["headSha"]);

    call(&orch, json!({"action": "resume_quota", "taskId": task_id}));
    let review = wait_team(&orch, &team_id, "in_review");
    assert_eq!(review["pipeline"][1]["status"], "approved");
    assert_eq!(review["attempt"], 1);
}

/// Avisos no celular: as transições reais geram só status curto, na ordem certa, sem a saída
/// do executor nem segredos; pergunta e limite de uso viram os avisos próprios.
#[test]
fn phone_notices_follow_real_transitions_without_code_or_secrets() {
    use crate::modules::notifications::message::EventKind;
    let leaky = format!(
        "echo 'segredo sk-ant-api03-AAAAAAAAAAAAAAAAAAAAAAAAAAAA e diff --git a/x' >&2\n{EXECUTOR}"
    );
    let (_dir, repo, orch) = fixture();
    let project = call(
        &orch,
        json!({"action": "create_project", "name": "Projeto Celular", "repoPath": repo,
               "baseRef": "main", "verifyCommand": VERIFY, "executorCommand": leaky}),
    );
    let task = call(
        &orch,
        json!({"action": "create_task", "projectId": project["id"], "title": "Ajustar valor do celular"}),
    );
    let id = task["id"].as_str().unwrap().to_string();
    call(&orch, json!({"action": "start", "taskId": id}));
    wait_stage(&orch, &id, "fixing");
    call(
        &orch,
        json!({"action": "retry", "taskId": id, "attempt": 1}),
    );
    wait_stage(&orch, &id, "in_review");

    let mine = |kinds_only: bool| -> Vec<crate::modules::notifications::message::Notice> {
        let sink = crate::modules::notifications::TEST_SINK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        sink.iter()
            .filter(|n| n.dedupe_key.starts_with(&id))
            .filter(|n| !kinds_only || n.kind != EventKind::Test)
            .cloned()
            .collect()
    };
    let notices = mine(true);
    let kinds: Vec<EventKind> = notices.iter().map(|n| n.kind).collect();
    assert_eq!(
        kinds,
        vec![
            EventKind::TaskDone,
            EventKind::VerifyFailed,
            EventKind::TaskDone,
            EventKind::ReadyForApproval
        ]
    );
    for n in &notices {
        let r = n.render();
        let all = format!("{}\n{}", r.title, r.body);
        assert!(all.contains("Projeto: Projeto Celular"), "{all}");
        assert!(all.contains("Tarefa: Ajustar valor do celular"), "{all}");
        for banned in ["sk-ant", "diff --git", "value.txt", "SHA"] {
            assert!(!all.contains(banned), "vazou {banned}: {all}");
        }
    }
    assert!(notices[1].detail.contains("Tentativa 1 de"));

    // Pergunta do agente: vira aviso com a pergunta limpa (sem bloco de código nem token).
    {
        let mut state = orch.lock_state();
        let idx = Orchestrator::task_idx(&state, &id).unwrap();
        Orchestrator::ask_user(
            &mut state,
            idx,
            0,
            None,
            2,
            "Posso trocar a chave ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 aqui?\n```rust\nfn main() {}\n```".into(),
            vec!["Sim".into(), "Não".into()],
            Stage::Running,
        );
    }
    let last = mine(true).pop().unwrap();
    assert_eq!(last.kind, EventKind::WaitingUser);
    assert!(
        last.detail
            .contains("Implementador perguntou: Posso trocar a chave [oculto] aqui?"),
        "{}",
        last.detail
    );
    assert!(last.detail.contains("Opções: Sim / Não"));
    assert!(!last.detail.contains("fn main"));

    // Limite de uso: reconhecido pelo texto fixo do executor nativo, sem repetir o motivo.
    let state = orch.lock_state();
    let idx = Orchestrator::task_idx(&state, &id).unwrap();
    let reason = format!("{} claude atingido. tail: segredo", native::QUOTA_MARK);
    let n = notify::notice_for(&state, idx, Stage::Running, Stage::Fixing, &reason).unwrap();
    assert_eq!(n.kind, EventKind::Quota);
    assert!(!n.detail.contains("segredo"));
    let paused =
        notify::notice_for(&state, idx, Stage::Running, Stage::QuotaPaused, &reason).unwrap();
    assert!(paused.detail.contains("pausada"));
    let resumed = notify::notice_for(
        &state,
        idx,
        Stage::QuotaPaused,
        Stage::Running,
        "Retomada após a cota",
    )
    .unwrap();
    assert_eq!(resumed.kind, EventKind::Quota);
    assert!(resumed.detail.contains("retomada"));
    // Transições sem interesse não geram aviso.
    assert!(notify::notice_for(&state, idx, Stage::Queued, Stage::Running, "x").is_none());
}

#[test]
fn start_recovers_from_leftover_worktree_of_an_interrupted_start() {
    let (_dir, repo, orch) = fixture();
    let project = call(
        &orch,
        json!({"action": "create_project", "name": "Restos", "repoPath": repo,
               "baseRef": "main", "verifyCommand": "true"}),
    );
    let task = call(
        &orch,
        json!({"action": "create_task", "projectId": project["id"], "title": "Retomar"}),
    );
    let id = task["id"].as_str().unwrap().to_string();
    // A start that created the worktree and branch but died before recording them.
    let leftover = orch.root.join("worktrees").join(&id);
    git::git(
        &repo,
        &[
            "worktree",
            "add",
            "-b",
            &format!("orq/{id}"),
            &leftover.to_string_lossy(),
            "main",
        ],
    )
    .unwrap();
    assert!(leftover.exists());

    let started = call(&orch, json!({"action": "start", "taskId": id}));
    assert_eq!(started["stage"], "running");
    assert_eq!(started["worktree"]["branch"], format!("orq/{id}"));
    assert_eq!(
        git::head(&leftover).unwrap(),
        git::resolve_commit(&repo, "main").unwrap()
    );
}

/// Comparar com agentes nativos: os candidatos começam juntos, mas o supervisor nativo só roda
/// um por vez. Ninguém falha como "ocupado"; cada um espera a vez e entrega.
#[test]
fn native_candidates_wait_their_turn_instead_of_failing_busy() {
    use std::sync::atomic::{AtomicU32, Ordering};
    let (_dir, repo, orch) = fixture();
    let in_flight = Arc::new(AtomicU32::new(0));
    let max_seen = Arc::new(AtomicU32::new(0));
    let polls = Arc::new(Mutex::new(std::collections::HashMap::<String, u32>::new()));
    let (inf, max, pl) = (in_flight.clone(), max_seen.clone(), polls.clone());
    let bridge: native::Bridge = Arc::new(move |p: Value| match p["action"].as_str().unwrap() {
        "run" => {
            let now = inf.fetch_add(1, Ordering::SeqCst) + 1;
            max.fetch_max(now, Ordering::SeqCst);
            let cwd = PathBuf::from(p["cwd"].as_str().unwrap());
            std::fs::write(cwd.join("value.txt"), "2\n").unwrap();
            Ok(json!({"id": cwd.to_string_lossy()}))
        }
        "job" => {
            let id = p["id"].as_str().unwrap().to_string();
            let mut m = pl.lock().unwrap();
            let n = m.entry(id).or_insert(0);
            *n += 1;
            if *n < 3 {
                return Ok(json!({"status": "running", "output": ""}));
            }
            inf.fetch_sub(1, Ordering::SeqCst);
            Ok(json!({"status": "completed", "output": "[output] feito\n"}))
        }
        _ => Ok(json!({})),
    });
    *native::TEST_BRIDGE.lock().unwrap() = Some((bridge, Duration::from_millis(10)));

    let project = call(
        &orch,
        json!({"action": "create_project", "name": "Fila", "repoPath": repo, "baseRef": "main",
               "verifyCommand": VERIFY}),
    );
    let cmp = call(
        &orch,
        json!({"action": "create_comparison", "projectId": project["id"], "title": "Valor 2",
               "brief": "Troque para 2", "start": true,
               "candidates": [{"label": "A", "executorCommand": "native:claude:sonnet"},
                              {"label": "B", "executorCommand": "native:codex:gpt-x"},
                              {"label": "C", "executorCommand": "native:claude:opus"}]}),
    );
    let ids: Vec<String> = orch
        .lock_state()
        .tasks
        .iter()
        .filter(|t| t.comparison_id.as_deref() == cmp["id"].as_str())
        .map(|t| t.id.clone())
        .collect();
    assert_eq!(ids.len(), 3);
    for id in &ids {
        let v = wait_stage(&orch, id, "in_review");
        assert_eq!(v["currentDelivery"]["check"]["status"], "passed");
    }
    assert_eq!(
        max_seen.load(Ordering::SeqCst),
        1,
        "only one native run at a time"
    );
    *native::TEST_BRIDGE.lock().unwrap() = None;
}

// ----- Dividir -----------------------------------------------------------------------------

const SPLIT_PLANNER: &str = r#"printf '{"parts":[{"title":"Arquivo A","brief":"crie a.txt"},{"title":"Arquivo B","brief":"crie b.txt"}]}' > "$ORQ_PLAN""#;

const SPLIT_WORKER: &str = r#"
set -e
case "$ORQ_BRIEF" in
  *"Sua parte (1 de 2)"*) f=a.txt ;;
  *) f=b.txt ;;
esac
echo "$f" > "$f"
git add "$f"
git -c user.name=w -c user.email=w@local commit -qm "parte $f"
"#;

/// Both parts write the same file with different content: the merge must stop with a conflict.
const SPLIT_CLASH: &str = r#"
set -e
case "$ORQ_BRIEF" in *"Sua parte (1 de 2)"*) echo um > value.txt ;; *) echo dois > value.txt ;; esac
git add value.txt
git -c user.name=w -c user.email=w@local commit -qm "muda value"
"#;

fn wait_split(orch: &Arc<Orchestrator>, id: &str, status: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let view = call(orch, json!({"action": "get_split", "splitId": id}));
        if view["status"] == status {
            return view;
        }
        assert!(
            Instant::now() < deadline,
            "tempo esgotado esperando {status}; status {} ({}): {}",
            view["status"],
            view["planNote"],
            view["mergeNote"]
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn split_plans_parts_runs_them_and_verifies_the_merged_sha() {
    let (_dir, repo, orch) = fixture();
    let project = call(
        &orch,
        json!({"action": "create_project", "name": "Dividir", "repoPath": repo,
               "baseRef": "main", "verifyCommand": "test -s value.txt"}),
    );
    // One worker is not enough to split.
    assert!(orch
        .dispatch(
            json!({"action": "create_split", "projectId": project["id"], "title": "x",
            "workers": [SPLIT_WORKER], "parts": [{"title": "só uma"}]})
        )
        .is_err());
    let split = call(
        &orch,
        json!({"action": "create_split", "projectId": project["id"], "title": "Dois arquivos",
               "brief": "crie a.txt e b.txt", "planner": SPLIT_PLANNER,
               "workers": [SPLIT_WORKER, SPLIT_WORKER]}),
    );
    let id = split["id"].as_str().unwrap().to_string();
    let view = wait_split(&orch, &id, "in_review");
    assert_eq!(view["parts"].as_array().unwrap().len(), 2);
    assert_eq!(view["parts"][0]["title"], "Arquivo A");
    let int_task = view["integration"]["taskId"].as_str().unwrap().to_string();
    let task = wait_stage(&orch, &int_task, "in_review");
    let sha = task["currentDelivery"]["headSha"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(task["currentDelivery"]["check"]["status"], "passed");
    // The verified SHA has both parts.
    let files = git::git(&repo, &["ls-tree", "--name-only", &sha]).unwrap();
    assert!(
        files.contains("a.txt") && files.contains("b.txt"),
        "{files}"
    );
    // Asking again with the same part SHAs does not merge twice.
    let again = call(&orch, json!({"action": "integrate_split", "splitId": id}));
    assert_eq!(again["duplicate"], true);
    // The user's approval is bound to the merged, tested SHA.
    call(
        &orch,
        json!({"action": "decide", "taskId": int_task, "choice": "approve", "sha": sha, "actor": "theo", "idempotencyKey": "k-split"}),
    );
    wait_split(&orch, &id, "approved");
    let listed = call(&orch, json!({"action": "list"}));
    assert_eq!(listed["splits"][0]["id"], id.as_str());
}

#[test]
fn split_stops_on_conflict_and_names_the_part_and_file() {
    let (_dir, repo, orch) = fixture();
    let project = call(
        &orch,
        json!({"action": "create_project", "name": "Conflito", "repoPath": repo,
               "baseRef": "main", "verifyCommand": "test -s value.txt"}),
    );
    let split = call(
        &orch,
        json!({"action": "create_split", "projectId": project["id"], "title": "Choque",
               "workers": [SPLIT_CLASH],
               "parts": [{"title": "Um", "brief": "1"}, {"title": "Dois", "brief": "2"}]}),
    );
    let id = split["id"].as_str().unwrap().to_string();
    assert_eq!(split["planner"], "manual");
    let view = wait_split(&orch, &id, "conflict");
    let note = view["mergeNote"].as_str().unwrap();
    assert!(
        note.contains("Parte 2") && note.contains("value.txt"),
        "{note}"
    );
    assert_eq!(view["integration"]["stage"], "blocked");
}
