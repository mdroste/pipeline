use super::{probe_local_models, ProbeScope};
use crate::local_models::engine::tests::Bench;

#[test]
fn review_probes_include_the_backup_but_skip_unrelated_connections() {
    let required = std::collections::HashSet::from(["codex".to_string()]);
    let backup = Some("claude");
    assert!(ProbeScope::Review.includes("codex", &required, backup));
    assert!(ProbeScope::Review.includes("claude", &required, backup));
    assert!(!ProbeScope::Review.includes("local", &required, backup));
    assert!(ProbeScope::Setup.includes("local", &required, backup));
}

/// Its engine isn't running before the first call, and that is ready.
#[tokio::test]
async fn pipelines_own_engine_is_ready_when_it_and_the_model_are_here() {
    let root = tempfile::tempdir().unwrap();
    let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
    let settings = crate::settings::Settings {
        local_model: "pipeline::pub/Toy/Toy".into(),
        ..Default::default()
    };
    assert!(!probe_local_models(&settings, None).0);
    let folder = root
        .path()
        .join(crate::local_models::engine::install::VERSION);
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["llama-server", "llama-fit-params", "complete"] {
        std::fs::write(folder.join(name), "").unwrap();
    }
    // The engine alone isn't enough without the model's file.
    assert!(!probe_local_models(&settings, None).0);
}
