//! The macOS menu bar: Tauri's default menu plus Settings in the app menu,
//! New Conversation in File, and sidebar, Back, and Forward items in View.
//!
//! The frontend owns whether the sidebar is folded, because that also depends
//! on the window width. The item only reports clicks, and the frontend reports
//! back so the item's title stays true. Other platforms have no menu bar, so
//! the report is a no-op there. Back and Forward also only report clicks: the
//! frontend's router knows where the session's history can go, and the page
//! handles their keys first, so a text field keeps them. Settings and New
//! Conversation report clicks the same way; the page owns what they open and
//! takes their keys first, so a key press never opens two of anything.

use tauri::{AppHandle, Manager};

const HIDE_SIDEBAR: &str = "Collapse Sidebar";
const SHOW_SIDEBAR: &str = "Expand Sidebar";

/// `Menu::get` searches only the top level, so the item is kept for retitling.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
struct SidebarItem(tauri::menu::MenuItem<tauri::Wry>);

#[cfg(target_os = "macos")]
const TOGGLE_SIDEBAR_ID: &str = "toggle-sidebar";
#[cfg(target_os = "macos")]
const HISTORY_BACK_ID: &str = "history-back";
#[cfg(target_os = "macos")]
const HISTORY_FORWARD_ID: &str = "history-forward";
#[cfg(target_os = "macos")]
const OPEN_SETTINGS_ID: &str = "open-settings";
#[cfg(target_os = "macos")]
const NEW_CONVERSATION_ID: &str = "new-conversation";

#[cfg(target_os = "macos")]
pub fn build(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{Menu, MenuItem, MenuItemKind, PredefinedMenuItem};

    let menu = Menu::default(app)?;
    let submenus: Vec<_> = menu
        .items()?
        .into_iter()
        .filter_map(|item| match item {
            MenuItemKind::Submenu(submenu) => Some(submenu),
            _ => None,
        })
        .collect();
    let named = |name: &str| {
        submenus
            .iter()
            .find(|submenu| submenu.text().is_ok_and(|text| text == name))
    };
    // The application menu comes first: About, a separator, then Settings.
    if let Some(application) = submenus.first() {
        let settings = MenuItem::with_id(app, OPEN_SETTINGS_ID, "Settings…", true, Some("Cmd+,"))?;
        application.insert_items(&[&settings, &PredefinedMenuItem::separator(app)?], 2)?;
    }
    if let Some(file) = named("File") {
        let conversation = MenuItem::with_id(
            app,
            NEW_CONVERSATION_ID,
            "New Conversation",
            true,
            Some("Cmd+N"),
        )?;
        file.prepend_items(&[&conversation, &PredefinedMenuItem::separator(app)?])?;
    }
    if let Some(view) = named("View") {
        let sidebar = MenuItem::with_id(
            app,
            TOGGLE_SIDEBAR_ID,
            HIDE_SIDEBAR,
            true,
            Some("Cmd+Ctrl+S"),
        )?;
        let back = MenuItem::with_id(app, HISTORY_BACK_ID, "Back", true, Some("Cmd+["))?;
        let forward = MenuItem::with_id(app, HISTORY_FORWARD_ID, "Forward", true, Some("Cmd+]"))?;
        view.prepend_items(&[
            &sidebar,
            &PredefinedMenuItem::separator(app)?,
            &back,
            &forward,
            &PredefinedMenuItem::separator(app)?,
        ])?;
        app.manage(SidebarItem(sidebar));
    }
    Ok(menu)
}

#[cfg(target_os = "macos")]
pub fn handle_event(app: &AppHandle, event: tauri::menu::MenuEvent) {
    use tauri::Emitter;

    let name = match event.id().as_ref() {
        TOGGLE_SIDEBAR_ID => "menu:toggle-sidebar",
        HISTORY_BACK_ID => "menu:history-back",
        HISTORY_FORWARD_ID => "menu:history-forward",
        OPEN_SETTINGS_ID => "menu:open-settings",
        NEW_CONVERSATION_ID => "menu:new-conversation",
        _ => return,
    };
    let _ = app.emit_to("main", name, ());
}

/// Keep the View menu's title in step with the sidebar.
#[tauri::command]
pub fn set_sidebar_menu_collapsed(app: AppHandle, collapsed: bool) -> Result<(), String> {
    let Some(item) = app.try_state::<SidebarItem>() else {
        return Ok(());
    };
    item.0
        .set_text(if collapsed {
            SHOW_SIDEBAR
        } else {
            HIDE_SIDEBAR
        })
        .map_err(|error| format!("failed to update the View menu: {error}"))
}
