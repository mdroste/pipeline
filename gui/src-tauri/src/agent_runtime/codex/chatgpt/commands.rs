//! The commands for signing in to ChatGPT and out again, and for the account's state
//! and models.
use super::{connect, AccountLogin, ChatgptAccount, Choice, LoginStart, ModelCatalog, Status};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

/// How long the browser has to come for the sign-in page before it is opened
/// again. One that updates itself as it opens forgets the page it was given.
const REOPEN_AFTER: [Duration; 2] = [Duration::from_secs(6), Duration::from_secs(20)];

#[tauri::command]
pub(crate) async fn chatgpt_account_status(
    app: tauri::AppHandle,
    refresh_token: Option<bool>,
) -> Result<Status, String> {
    let owner = connect().await?;
    ensure_event_bridge(app, &owner);
    owner.status(refresh_token.unwrap_or(false)).await
}

/// Signs in to the account used last, or adds another one.
#[tauri::command]
pub(crate) async fn chatgpt_login_start(
    app: tauri::AppHandle,
    another: Option<bool>,
) -> Result<AccountLogin, String> {
    let choice = if another.unwrap_or(false) {
        Choice::Another
    } else {
        Choice::Last
    };
    begin_browser_login(app, choice)
        .await
        .map(|(login, _)| login)
}

/// Signs in to an account this computer has used before.
#[tauri::command]
pub(crate) async fn chatgpt_select_existing_account(
    app: tauri::AppHandle,
    source: String,
) -> Result<AccountLogin, String> {
    begin_browser_login(app, Choice::Saved(&source))
        .await
        .map(|(login, _)| login)
}

pub(crate) async fn begin_browser_login(
    app: tauri::AppHandle,
    choice: Choice<'_>,
) -> Result<(AccountLogin, LoginStart), String> {
    let owner = connect().await?;
    ensure_event_bridge(app.clone(), &owner);
    let (login, browser) = owner.begin_login(choice).await?;
    let address = browser.address;
    let open = move || {
        use tauri_plugin_shell::ShellExt;
        #[allow(deprecated)]
        app.shell().open(&address, None).is_ok()
    };
    if !super::super::account::is_safe_auth_url(&browser.start.auth_url) || !open() {
        let _ = owner.cancel_login(&login.login_id, Some(login.epoch)).await;
        return Err("Could not open ChatGPT sign-in in the browser".into());
    }
    tokio::spawn(reopen_until_arrived(browser.arrived, open));
    Ok((login, browser.start))
}

/// Opens the sign-in page again until the browser comes for it, the sign-in
/// ends, or there are no tries left.
async fn reopen_until_arrived(mut arrived: watch::Receiver<bool>, open: impl Fn() -> bool) {
    for wait in REOPEN_AFTER {
        let settled = arrived.wait_for(|here| *here);
        if tokio::time::timeout(wait, settled).await.is_ok() {
            return;
        }
        open();
    }
}

#[tauri::command]
pub(crate) async fn chatgpt_login_cancel(login_id: String, epoch: u64) -> Result<bool, String> {
    connect().await?.cancel_login(&login_id, Some(epoch)).await
}

#[tauri::command]
pub(crate) async fn chatgpt_logout() -> Result<(), String> {
    connect().await?.logout().await
}

#[tauri::command]
pub(crate) async fn chatgpt_model_catalog() -> Result<ModelCatalog, String> {
    connect().await?.models().await
}

/// The person has read a first-use note; don't show it to this account again.
#[tauri::command]
pub(crate) async fn chatgpt_note_seen(note: String) -> Result<(), String> {
    connect().await?.note_seen(&note)
}

fn ensure_event_bridge(app: tauri::AppHandle, owner: &Arc<ChatgptAccount>) {
    static BRIDGE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if BRIDGE.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut events = owner.events.subscribe();
    tokio::spawn(async move {
        use tauri::Emitter;
        while let Ok(()) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) =
            events.recv().await
        {
            let _ = app.emit("chatgpt:account-changed", ());
        }
        BRIDGE.store(false, Ordering::Release);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[tokio::test(start_paused = true)]
    async fn the_page_opens_again_only_while_the_browser_has_not_come() {
        let opened = AtomicUsize::new(0);
        let open = || {
            opened.fetch_add(1, Ordering::Relaxed);
            true
        };
        // It never comes: two more tries, then it's left to the person.
        let (_waiting, arrived) = watch::channel(false);
        reopen_until_arrived(arrived, open).await;
        assert_eq!(opened.swap(0, Ordering::Relaxed), 2);

        // It comes after the second try.
        let (arriving, arrived) = watch::channel(false);
        let coming = async {
            tokio::time::sleep(REOPEN_AFTER[0] + Duration::from_secs(1)).await;
            arriving.send_replace(true);
        };
        tokio::join!(reopen_until_arrived(arrived, open), coming);
        assert_eq!(opened.swap(0, Ordering::Relaxed), 1);

        // It came at once, or the sign-in was cancelled.
        let (arriving, arrived) = watch::channel(true);
        reopen_until_arrived(arrived, open).await;
        drop(arriving);
        let (ended, arrived) = watch::channel(false);
        drop(ended);
        reopen_until_arrived(arrived, open).await;
        assert_eq!(opened.load(Ordering::Relaxed), 0);
    }
}
