use super::*;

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
    let (login, page) = owner.begin_login(choice).await?;
    use tauri_plugin_shell::ShellExt;
    #[allow(deprecated)]
    if !super::super::account::is_safe_auth_url(&page.auth_url)
        || app.shell().open(&page.auth_url, None).is_err()
    {
        let _ = owner.cancel_login(&login.login_id, Some(login.epoch)).await;
        return Err("Could not open ChatGPT sign-in in the browser".into());
    }
    Ok((login, page))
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
