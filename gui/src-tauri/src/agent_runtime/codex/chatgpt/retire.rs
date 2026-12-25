//! Ends the sign-in earlier versions of Pipeline made through Codex.
//!
//! It stays on disk, unused, until the new sign-in works, so going back to an
//! older version before then still finds it. Signing it out through Codex also
//! revokes it. Conversations and Reviews once had sign-ins of their own, which
//! older versions copied from; those files go too.

use crate::agent_runtime::codex::session::NativeSession;
use crate::safety::{private_directory, private_write};
use std::path::{Path, PathBuf};

const UNCONFIRMED: &str = "Pipeline removed its earlier ChatGPT sign-in from this computer, but \
     ChatGPT didn't confirm that it ended. To end it yourself, open Settings → Security and login \
     in ChatGPT.";

fn current(root: &Path) -> PathBuf {
    root.join("codex").join("auth.json")
}

fn older(user_home: &Path) -> [PathBuf; 2] {
    [
        user_home.join(".pipeline/workbench/codex/auth.json"),
        user_home.join(".pipeline/providers/workflows/codex/auth.json"),
    ]
}

/// A sign-in Pipeline made: a small regular file with ChatGPT tokens. A link or
/// another kind of credential was never ours to end.
fn ours(path: &Path) -> bool {
    use std::io::Read;
    const MAX_BYTES: u64 = 128 * 1024;
    let regular = std::fs::symlink_metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.len() <= MAX_BYTES);
    if !regular {
        return false;
    }
    let mut text = String::new();
    crate::safety::open_regular_file(path)
        .ok()
        .and_then(|file| file.take(MAX_BYTES).read_to_string(&mut text).ok())
        .and_then(|_| serde_json::from_str::<serde_json::Value>(&text).ok())
        .is_some_and(|saved| saved["tokens"]["refresh_token"].is_string())
}

pub(super) fn waiting(root: &Path, user_home: &Path) -> bool {
    std::iter::once(current(root))
        .chain(older(user_home))
        .any(|path| ours(&path))
}

/// Signs the earlier account out and removes its files. The error says what the
/// person may still want to do.
pub(super) async fn finish(root: &Path, user_home: &Path) -> Result<(), String> {
    let mut confirmed = true;
    if ours(&current(root)) {
        confirmed = sign_out(root).await.is_ok();
    }
    let mut removed = true;
    for path in std::iter::once(current(root)).chain(older(user_home)) {
        if ours(&path) {
            removed &= std::fs::remove_file(&path).is_ok();
        }
    }
    // Marks older versions left behind mean nothing now.
    let _ = std::fs::remove_file(root.join("account-migration-v1"));
    if !removed {
        return Err("An earlier ChatGPT sign-in could not be removed from this computer".into());
    }
    if confirmed {
        Ok(())
    } else {
        Err(UNCONFIRMED.into())
    }
}

async fn sign_out(root: &Path) -> Result<(), String> {
    let resolved = crate::deps::resolve_command("codex").ok_or("Codex is not installed")?;
    let (home, empty) = (root.join("codex"), root.join("empty"));
    private_directory(&empty)?;
    private_write(
        &home.join("config.toml"),
        b"cli_auth_credentials_store = \"file\"\nmodel_provider = \"openai\"\n",
    )?;
    let native = NativeSession::launch_resolved(
        &resolved,
        &home,
        &empty,
        0,
        super::provider::CLIENT_NAME,
        super::provider::CLIENT_TITLE,
        &[],
    )
    .await?;
    let ended = native.client.logout().await.map_err(|e| e.to_string());
    native.shutdown().await;
    ended
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_pipelines_own_sign_ins_are_removed() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("chatgpt");
        std::fs::create_dir_all(root.join("codex")).unwrap();
        assert!(!waiting(&root, temp.path()));
        let [conversations, reviews] = older(temp.path());
        for path in [&conversations, &reviews] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        }
        std::fs::write(&conversations, r#"{"tokens":{"refresh_token":"fixture"}}"#).unwrap();
        std::fs::write(&reviews, r#"{"OPENAI_API_KEY":"not-a-chatgpt-sign-in"}"#).unwrap();
        assert!(waiting(&root, temp.path()));
        finish(&root, temp.path()).await.unwrap();
        assert!(!conversations.exists());
        assert!(reviews.exists());
        assert!(!waiting(&root, temp.path()));
    }
}
