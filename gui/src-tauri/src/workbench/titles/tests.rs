use super::super::store::{TranscriptItem, WorkbenchSession};
use super::*;
use crate::connections::models::ReasoningEffortOption;
use serde_json::json;

fn model(id: &str, is_default: bool, efforts: &[&str]) -> WorkspaceModel {
    WorkspaceModel {
        id: id.to_string(),
        model: id.to_string(),
        display_name: id.to_string(),
        description: String::new(),
        is_default,
        default_reasoning_effort: efforts.first().map(|s| s.to_string()).unwrap_or_default(),
        supported_reasoning_efforts: efforts
            .iter()
            .map(|effort| ReasoningEffortOption {
                reasoning_effort: effort.to_string(),
                description: String::new(),
            })
            .collect(),
    }
}

fn item(kind: &str, text: &str, is_final: bool) -> TranscriptItem {
    TranscriptItem {
        id: format!("{kind}-{}", text.len()),
        turn_id: None,
        provider_item_id: format!("p-{kind}-{}", text.len()),
        item_kind: kind.to_string(),
        payload: json!({ "text": text }),
        is_final,
        created_at: "now".to_string(),
        updated_at: "now".to_string(),
    }
}

fn snapshot(items: Vec<TranscriptItem>) -> ConversationSnapshot {
    ConversationSnapshot {
        folder: None,
        inherited_mode: None,
        older_cursor: None,
        workspace: None,
        session: WorkbenchSession {
            id: "session".to_string(),
            workspace_id: None,
            paper_id: None,
            title: DEFAULT_TITLE.to_string(),
            preset_id: None,
            overrides: json!({}),
            draft: String::new(),
            revision: 1,
            archived_at: None,
            created_at: "now".to_string(),
            updated_at: "now".to_string(),
            started: None,
        },
        active_binding: None,
        turns: Vec::new(),
        items,
        sequence: 1,
    }
}

#[test]
fn sanitizes_model_replies_into_bounded_titles() {
    assert_eq!(
        sanitize_title("\"Identification in panel data.\"\n\nExtra line").as_deref(),
        Some("Identification in panel data")
    );
    assert_eq!(
        sanitize_title("Title: **Welfare effects of tariffs**").as_deref(),
        Some("Welfare effects of tariffs")
    );
    assert_eq!(sanitize_title("   \n  ").as_deref(), None);
    assert_eq!(sanitize_title("New conversation").as_deref(), None);
    let long = sanitize_title(&"word ".repeat(60)).unwrap();
    assert!(long.chars().count() <= MAX_TITLE_CHARS + 1);
    assert!(long.ends_with('…'));
}

#[test]
fn automatic_model_choice_prefers_small_models_and_lowest_effort() {
    let catalog = vec![
        model("gpt-large", true, &["medium", "high"]),
        model("gpt-large-mini", false, &["high", "low", "medium"]),
    ];
    let automatic = TitlePreferences::default();
    assert_eq!(
        choose_model(&catalog, &automatic),
        Some(("gpt-large-mini".to_string(), Some("low".to_string())))
    );
    let pinned = TitlePreferences {
        enabled: true,
        model: Some("gpt-large".to_string()),
        effort: Some("high".to_string()),
    };
    assert_eq!(
        choose_model(&catalog, &pinned),
        Some(("gpt-large".to_string(), Some("high".to_string())))
    );
    let unavailable = TitlePreferences {
        enabled: true,
        model: Some("gone".to_string()),
        effort: Some("xhigh".to_string()),
    };
    assert_eq!(
        choose_model(&catalog, &unavailable),
        Some(("gpt-large-mini".to_string(), Some("low".to_string())))
    );
    assert_eq!(choose_model(&[], &automatic), None);
    let default_only = vec![model("gpt-a", false, &[]), model("gpt-b", true, &[])];
    assert_eq!(
        choose_model(&default_only, &automatic),
        Some(("gpt-b".to_string(), None))
    );
}

#[test]
fn first_exchange_requires_a_final_reply_after_the_first_prompt() {
    assert_eq!(first_exchange(&snapshot(Vec::new())), None);
    let only_user = snapshot(vec![item("userMessage", "Why does the IV fail?", true)]);
    assert_eq!(first_exchange(&only_user), None);
    let streaming = snapshot(vec![
        item("userMessage", "Why does the IV fail?", true),
        item("agentMessage", "Because…", false),
    ]);
    assert_eq!(first_exchange(&streaming), None);
    let complete = snapshot(vec![
        item("agentMessage", "Stray greeting", true),
        item("userMessage", "Why does the IV fail?", true),
        item("commandExecution", "ls", true),
        item(
            "agentMessage",
            "The exclusion restriction is violated.",
            true,
        ),
        item("userMessage", "Later question", true),
    ]);
    assert_eq!(
        first_exchange(&complete),
        Some((
            "Why does the IV fail?".to_string(),
            "The exclusion restriction is violated.".to_string()
        ))
    );
    let prompt = title_prompt(
        "Why does the IV fail?",
        "The exclusion restriction is violated.",
    );
    assert!(prompt.contains("<user_message>\nWhy does the IV fail?"));
    assert!(prompt.ends_with("Reply with only the title."));
}

#[test]
fn preferences_round_trip_through_the_store_with_defaults() {
    let temporary = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temporary.path().join("store")).unwrap();
    assert_eq!(
        load_preferences(&store).unwrap(),
        TitlePreferences::default()
    );
    let saved = save_preferences(
        &store,
        TitlePreferences {
            enabled: false,
            model: Some("  gpt-mini ".to_string()),
            effort: Some(String::new()),
        },
    )
    .unwrap();
    assert_eq!(saved.model.as_deref(), Some("gpt-mini"));
    assert_eq!(saved.effort, None);
    assert_eq!(load_preferences(&store).unwrap(), saved);
    assert!(save_preferences(
        &store,
        TitlePreferences {
            enabled: true,
            model: Some("bad\nmodel".to_string()),
            effort: None,
        },
    )
    .is_err());
    assert!(is_default_title(" New conversation "));
    assert!(is_default_title("Selected passage"));
    assert!(!is_default_title("Selected passages in chapter 2"));
}
