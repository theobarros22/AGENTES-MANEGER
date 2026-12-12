//! Canais contra um servidor HTTP simulado (sem credenciais reais): formato da chamada ao
//! Telegram e ao ntfy, erros sem token, configuração cifrada pelo contrato `dispatch`.
use super::config::{self, NtfyTarget, Resolved, TelegramTarget};
use super::message::{clean, looks_secret, EventKind, Notice};
use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex as StdMutex};

#[derive(Debug, Clone)]
struct Seen {
    path: String,
    auth: Option<String>,
    body: Value,
}

/// Servidor mínimo: responde `reply(path)` a cada requisição e guarda o que recebeu.
fn mock(
    reply: impl Fn(&str) -> (u16, Value) + Send + 'static,
) -> (String, Arc<StdMutex<Vec<Seen>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(StdMutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
            let (mut len, mut auth) = (0usize, None);
            loop {
                let mut h = String::new();
                reader.read_line(&mut h).unwrap();
                let h = h.trim_end();
                if h.is_empty() {
                    break;
                }
                let (k, v) = h.split_once(':').unwrap_or((h, ""));
                match k.to_ascii_lowercase().as_str() {
                    "content-length" => len = v.trim().parse().unwrap_or(0),
                    "authorization" => auth = Some(v.trim().to_string()),
                    _ => {}
                }
            }
            let mut body = vec![0; len];
            reader.read_exact(&mut body).unwrap();
            let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            log.lock().unwrap().push(Seen {
                path: path.clone(),
                auth,
                body,
            });
            let (status, json) = reply(&path);
            let text = json.to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                text.len()
            );
        }
    });
    (addr, seen)
}

const TOKEN: &str = "123456789:AAH-fake_token_for_tests_0123456789ab";

fn notice() -> Notice {
    Notice {
        kind: EventKind::ReadyForApproval,
        project: "Loja".into(),
        task: "Arrumar o checkout".into(),
        dedupe_key: "t1:1:ready".into(),
        detail: "A verificação passou. Abra o app para revisar e aprovar.".into(),
    }
}

fn resolved(tg: Option<TelegramTarget>, ntfy: Option<NtfyTarget>) -> Resolved {
    Resolved {
        enabled: true,
        events: Default::default(),
        telegram: tg,
        ntfy,
    }
}

#[test]
fn telegram_sends_plain_status_to_chat() {
    let (base, seen) = mock(|_| (200, json!({"ok": true, "result": {}})));
    let cfg = resolved(
        Some(TelegramTarget {
            api_base: base,
            token: TOKEN.into(),
            chat_id: "42".into(),
        }),
        None,
    );
    let out = send_with(&cfg, &notice());
    assert!(out[0].ok, "{:?}", out[0].error);
    let s = seen.lock().unwrap()[0].clone();
    assert_eq!(s.path, format!("/bot{TOKEN}/sendMessage"));
    assert_eq!(s.body["chat_id"], "42");
    let text = s.body["text"].as_str().unwrap();
    assert!(text.starts_with("✅ Pronto para aprovar\n\nProjeto: Loja\nTarefa: Arrumar o checkout"));
    assert!(
        s.body.get("parse_mode").is_none(),
        "texto simples, sem Markdown"
    );
}

#[test]
fn telegram_error_hides_token_and_explains() {
    let (base, _) = mock(|_| {
        (
            400,
            json!({"ok": false, "description": "Bad Request: chat not found"}),
        )
    });
    let cfg = resolved(
        Some(TelegramTarget {
            api_base: base,
            token: TOKEN.into(),
            chat_id: "42".into(),
        }),
        None,
    );
    let err = send_with(&cfg, &notice())[0].error.clone().unwrap();
    assert!(
        err.contains("chat not found") && err.contains("/start"),
        "{err}"
    );
    assert!(!err.contains("AAH-fake"), "{err}");

    // Servidor fora do ar: a URL (com token) não aparece no erro.
    let cfg = resolved(
        Some(TelegramTarget {
            api_base: "http://127.0.0.1:9".into(),
            token: TOKEN.into(),
            chat_id: "42".into(),
        }),
        None,
    );
    let err = send_with(&cfg, &notice())[0].error.clone().unwrap();
    assert!(
        !err.contains("AAH-fake") && !err.contains("123456789"),
        "{err}"
    );
}

#[test]
fn ntfy_publishes_json_with_priority_and_token() {
    let (base, seen) = mock(|_| (200, json!({"id": "x"})));
    let cfg = resolved(
        None,
        Some(NtfyTarget {
            server: base,
            topic: "agentes-abc123".into(),
            access_token: Some("tk_secret".into()),
        }),
    );
    let out = send_with(&cfg, &notice());
    assert!(out[0].ok, "{:?}", out[0].error);
    let s = seen.lock().unwrap()[0].clone();
    assert_eq!(s.path, "/");
    assert_eq!(s.auth.as_deref(), Some("Bearer tk_secret"));
    assert_eq!(s.body["topic"], "agentes-abc123");
    assert_eq!(s.body["title"], "✅ Pronto para aprovar");
    assert_eq!(s.body["priority"], 4);
    assert_eq!(s.body["tags"][0], "white_check_mark");

    let (base, _) = mock(|_| (403, json!({"error": "forbidden agentes-abc123"})));
    let cfg = resolved(
        None,
        Some(NtfyTarget {
            server: base,
            topic: "agentes-abc123".into(),
            access_token: None,
        }),
    );
    let err = send_with(&cfg, &notice())[0].error.clone().unwrap();
    assert!(
        err.contains("token de acesso") && !err.contains("agentes-abc123"),
        "{err}"
    );
}

#[test]
fn gate_dedupes_and_limits_rate() {
    let mut g = Gate::default();
    let t0 = std::time::Instant::now();
    let n = notice();
    assert!(g.admit(&n, t0));
    assert!(!g.admit(&n, t0), "mesmo evento da mesma tarefa só uma vez");
    assert!(g.admit(&n, t0 + DEDUPE_WINDOW + Duration::from_secs(1)));
    let mut g = Gate::default();
    for i in 0..MAX_PER_MINUTE {
        let mut m = notice();
        m.dedupe_key = format!("k{i}");
        assert!(g.admit(&m, t0));
    }
    let mut m = notice();
    m.dedupe_key = "extra".into();
    assert!(!g.admit(&m, t0));
}

#[test]
fn cleaning_drops_code_and_secrets() {
    let s = clean(
        "Use `rm -rf /` ou\n```sh\ncat .env\n```\n com sk-proj-ABCDEFGHIJKLMNOP1234 ok",
        200,
    );
    assert!(
        !s.contains("rm -rf") && !s.contains(".env") && !s.contains("sk-proj"),
        "{s}"
    );
    assert!(s.contains("[código omitido]") && s.contains("[oculto]"));
    assert!(looks_secret(TOKEN));
    assert!(looks_secret("3f2a9c0d1e4b5a6978877665544332211aabbccd"));
    assert!(!looks_secret("Arrumar"));
    assert_eq!(clean(&"a".repeat(300), 10).chars().count(), 10);
}

#[test]
fn validation() {
    assert!(config::valid_bot_token(TOKEN));
    assert!(!config::valid_bot_token("abc:def"));
    assert!(
        config::valid_chat_id("123456")
            && config::valid_chat_id("-100123")
            && config::valid_chat_id("@meu_canal")
    );
    assert!(!config::valid_chat_id("12a"));
    assert!(config::valid_topic("agentes-x_1") && !config::valid_topic("a/b"));
    assert!(config::valid_server("https://ntfy.sh") && !config::valid_server("ftp://x"));
}

/// Contrato real (`dispatch`): salvar cifra os segredos, "get" só mostra o final,
/// "test" envia pelo servidor simulado e registra o histórico sem o texto.
#[test]
fn dispatch_save_encrypts_and_test_sends() {
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("ABV_NOTIFICATIONS_DIR", dir.path());
    if std::env::var("ABV_MASTER_KEY").is_err() {
        std::env::set_var(
            "ABV_MASTER_KEY",
            "e268170df063e6d968d3b1369fbedd268e457a809ac8c40c7983fb583f327b45",
        );
    }
    let (base, seen) = mock(|path| {
        if path.ends_with("/getMe") {
            (200, json!({"ok": true, "result": {"username": "meu_bot"}}))
        } else if path.ends_with("/getUpdates") {
            (
                200,
                json!({"ok": true, "result": [
                    {"message": {"chat": {"id": 777, "first_name": "Teo", "type": "private"}}},
                    {"message": {"chat": {"id": 777, "first_name": "Teo", "type": "private"}}}
                ]}),
            )
        } else {
            (200, json!({"ok": true, "result": {}}))
        }
    });
    std::env::set_var("ABV_TELEGRAM_API_BASE", &base);

    assert!(dispatch_sync(json!({"action": "save", "telegram": {"bot_token": "ruim"}})).is_err());
    assert!(
        dispatch_sync(json!({"action": "test"})).is_err(),
        "sem canal configurado"
    );

    let chats = dispatch_sync(json!({"action": "telegram_chats", "bot_token": TOKEN})).unwrap();
    assert_eq!(chats["bot"], "meu_bot");
    assert_eq!(chats["chats"].as_array().unwrap().len(), 1);
    assert_eq!(chats["chats"][0]["id"], "777");

    let v = dispatch_sync(json!({"action": "save", "enabled": true,
        "events": {"task_done": true, "quota": false},
        "telegram": {"bot_token": TOKEN, "chat_id": "777"},
        "ntfy": {"server": format!("{base}/"), "topic": "agentes-xyz987"}}))
    .unwrap();
    assert_eq!(v["telegram"]["token_hint"], "…89ab");
    assert_eq!(v["ntfy"]["topic_hint"], "…z987");
    let raw = std::fs::read_to_string(dir.path().join("config.json")).unwrap();
    assert!(
        !raw.contains("AAH-fake") && !raw.contains("agentes-xyz987"),
        "segredos cifrados no disco"
    );

    // Salvar de novo sem token mantém o token anterior.
    dispatch_sync(json!({"action": "save", "telegram": {"chat_id": "778"}})).unwrap();
    let cfg = config::resolve(&config::load().unwrap()).unwrap();
    assert_eq!(cfg.telegram.as_ref().unwrap().token, TOKEN);
    assert_eq!(cfg.telegram.as_ref().unwrap().chat_id, "778");
    assert!(
        cfg.wants(EventKind::TaskDone)
            && !cfg.wants(EventKind::Quota)
            && cfg.wants(EventKind::WaitingUser)
    );

    let out = dispatch_sync(json!({"action": "test"})).unwrap();
    let results = out["results"].as_array().unwrap();
    assert_eq!(results.len(), 2);
    assert!(results.iter().all(|r| r["ok"] == true), "{results:?}");
    let seen = seen.lock().unwrap();
    assert!(seen
        .iter()
        .any(|s| s.path.ends_with("/sendMessage") && s.body["chat_id"] == "778"));
    assert!(seen
        .iter()
        .any(|s| s.path == "/" && s.body["topic"] == "agentes-xyz987"));
    let hist = std::fs::read_to_string(dir.path().join("history.json")).unwrap();
    assert!(
        !hist.contains("celular está conectado"),
        "histórico sem o texto enviado"
    );

    let v = dispatch_sync(json!({"action": "save", "enabled": false, "ntfy": {"remove": true}}))
        .unwrap();
    assert!(v["ntfy"].is_null());
    assert!(!config::resolve(&config::load().unwrap())
        .unwrap()
        .wants(EventKind::ReadyForApproval));
    std::env::remove_var("ABV_TELEGRAM_API_BASE");
}
