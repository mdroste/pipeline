//! Whether reviews can run on a ChatGPT plan, for the default provider of
//! someone who hasn't chosen one. It reads the saved sign-in and nothing else:
//! it never opens the account, renews a token or starts Codex, so loading
//! Settings can ask.

use super::store::Store;
use std::path::Path;

/// Signed in with permission to use the plan, with Codex installed to run it.
/// An unreadable sign-in counts as none.
pub(crate) fn plan_ready() -> bool {
    // Tests must not depend on the account of whoever runs them.
    !cfg!(test)
        && crate::home::dir()
            .is_some_and(|home| plan_saved(&super::account_root(&home), Store::open))
        && crate::deps::resolve_command("codex").is_some()
}

fn plan_saved(root: &Path, open: fn(&Path) -> Result<Store, String>) -> bool {
    // Opening the store would create its folders.
    root.join("account.enc").is_file()
        && open(root)
            .and_then(|store| store.read())
            .is_ok_and(|record| record.session.is_some_and(|session| session.plan()))
}

#[cfg(test)]
mod tests {
    use super::super::oauth::{Tokens, PLAN_SCOPE};
    use super::super::store::{Record, Registration, Session};
    use super::*;

    fn open(root: &Path) -> Result<Store, String> {
        Store::with_key(root, || Ok([7; 32]))
    }

    fn saved(root: &Path, scope: Option<&str>) {
        let store = open(root).unwrap();
        let mut record = Record::default();
        if let Some(scope) = scope {
            record.sign_in(Session::new(
                Registration {
                    client_id: "oaiapp_a".into(),
                    subject: "alice".into(),
                    email: None,
                },
                Tokens {
                    access_token: "access".into(),
                    refresh_token: "refresh".into(),
                    expires_in: 3600,
                    earliest_refresh_at: None,
                    scope: Some(scope.into()),
                    id_token: None,
                },
                1_000,
            ));
        }
        store.write(&record).unwrap();
    }

    #[test]
    fn only_a_saved_sign_in_that_may_use_the_plan_counts() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("chatgpt");
        assert!(!plan_saved(&root, open));
        assert!(!root.exists(), "asking must not create anything");

        saved(&root, None);
        assert!(!plan_saved(&root, open), "signed out");
        saved(&root, Some("openid"));
        assert!(!plan_saved(&root, open), "signed in without plan use");
        // The token has long expired; it can be renewed, so the plan is ready.
        saved(&root, Some(&format!("openid {PLAN_SCOPE}")));
        assert!(plan_saved(&root, open));

        std::fs::write(root.join("account.enc"), "damaged").unwrap();
        assert!(!plan_saved(&root, open));
    }
}
