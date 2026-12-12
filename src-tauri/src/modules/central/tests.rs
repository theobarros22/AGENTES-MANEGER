use super::chat;
use super::github::{valid_client_id, valid_full_name};
use super::projects::{github_repo_from_remote, redact_remote};
use super::store::{self, ChatMessage, Conversation, Usage};

fn conv(messages: Vec<(&str, &str)>) -> Conversation {
    Conversation {
        id: "abc-123".into(),
        title: "t".into(),
        project_id: None,
        model: "m".into(),
        created_at: 0,
        updated_at: 0,
        messages: messages
            .into_iter()
            .map(|(r, c)| ChatMessage {
                role: r.into(),
                content: c.into(),
                at: 0,
                model: None,
                usage: Some(Usage {
                    prompt_tokens: 1,
                    completion_tokens: 2,
                    total_tokens: 3,
                }),
                duration_ms: None,
            })
            .collect(),
    }
}

#[test]
fn remote_parsing() {
    assert_eq!(
        redact_remote("https://u:tok@github.com/a/b.git"),
        "https://github.com/a/b.git"
    );
    assert_eq!(
        redact_remote("git@github.com:a/b.git"),
        "git@github.com:a/b.git"
    );
    assert_eq!(
        github_repo_from_remote("https://x:y@github.com/Owner/Repo.git").as_deref(),
        Some("Owner/Repo")
    );
    assert_eq!(
        github_repo_from_remote("git@github.com:o/r.git").as_deref(),
        Some("o/r")
    );
    assert_eq!(github_repo_from_remote("https://gitlab.com/o/r.git"), None);
}

#[test]
fn input_validation() {
    assert!(valid_full_name("theobarros22/agentes-maneger"));
    assert!(!valid_full_name("../x"));
    assert!(!valid_full_name("a/b/c"));
    assert!(!valid_full_name("a/.."));
    assert!(valid_client_id("Iv1.0123456789abcdef"));
    assert!(!valid_client_id("x y"));
    assert!(chat::validate_user_text("   ").is_err());
}

#[test]
fn messages_skip_errors_and_include_project() {
    let c = conv(vec![
        ("user", "oi"),
        ("error", "falhou"),
        ("user", "de novo"),
        ("assistant", "ok"),
    ]);
    let msgs = chat::build_messages(&c, Some("Projeto: x"));
    assert_eq!(msgs.len(), 4);
    assert!(msgs[0]["content"].as_str().unwrap().contains("Projeto: x"));
    assert_eq!(msgs[3]["role"], "assistant");
    assert_eq!(c.total_tokens(), 12);
    assert_eq!(
        chat::title_from("\n  Corrigir login\nmais"),
        "Corrigir login"
    );
}

#[test]
fn conversation_roundtrip_and_path_guard() {
    let dir = std::env::temp_dir().join(format!("central-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(dir.join("conversations")).unwrap();
    let c = conv(vec![("user", "oi")]);
    store::save_conversation(&dir, &c).unwrap();
    assert_eq!(
        store::load_conversation(&dir, "abc-123")
            .unwrap()
            .messages
            .len(),
        1
    );
    assert_eq!(store::list_conversations(&dir).len(), 1);
    assert!(store::load_conversation(&dir, "../state").is_err());
    store::delete_conversation(&dir, "abc-123").unwrap();
    assert!(store::list_conversations(&dir).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
