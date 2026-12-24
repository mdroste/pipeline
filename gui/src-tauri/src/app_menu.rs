//! The macOS menu bar: Tauri's default menu plus Settings in the app menu, New
//! Conversation and Close Tab in File, and sidebar, Back, and Forward items in
//! View.
//!
//! Three default items are replaced. AppKit's own Quit ends the app before the
//! page can ask about running work, so ⌘Q goes through `app_close` instead.
//! Both Close items took ⌘W, which here closes a tab; the page falls back to
//! the window when no tab is open.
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
const CLOSE_TAB_ID: &str = "close-tab";
#[cfg(target_os = "macos")]
const CLOSE_WINDOW_ID: &str = "close-window";
#[cfg(target_os = "macos")]
const QUIT_ID: &str = "quit";

/// Take one of the default menu's own items out, by the start of its title.
#[cfg(target_os = "macos")]
fn take_out(submenu: &tauri::menu::Submenu<tauri::Wry>, title: &str) -> tauri::Result<()> {
    for item in submenu.items()? {
        if let tauri::menu::MenuItemKind::Predefined(own) = &item {
            // A title can keep its Windows mnemonic mark until it is drawn.
            if own.text()?.replace('&', "").starts_with(title) {
                return submenu.remove(&item);
            }
        }
    }
    eprintln!("The default menu has no {title} item");
    Ok(())
}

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
        take_out(application, "Quit")?;
        let title = format!("Quit {}", app.package_info().name);
        application.append(&MenuItem::with_id(
            app,
            QUIT_ID,
            title,
            true,
            Some("Cmd+Q"),
        )?)?;
    }
    if let Some(file) = named("File") {
        let conversation = MenuItem::with_id(
            app,
            NEW_CONVERSATION_ID,
            "New Conversation",
            true,
            Some("Cmd+N"),
        )?;
        let close_tab = MenuItem::with_id(app, CLOSE_TAB_ID, "Close Tab", true, Some("Cmd+W"))?;
        let close_window = MenuItem::with_id(
            app,
            CLOSE_WINDOW_ID,
            "Close Window",
            true,
            Some("Cmd+Shift+W"),
        )?;
        take_out(file, "Close")?;
        file.prepend_items(&[
            &conversation,
            &PredefinedMenuItem::separator(app)?,
            &close_tab,
            &close_window,
        ])?;
    }
    if let Some(window) = named("Window") {
        take_out(window, "Close")?;
        // Without it, the rule above it has nothing to divide.
        if let Some(MenuItemKind::Predefined(rule)) = window.items()?.last() {
            if rule.text()?.is_empty() {
                window.remove(rule)?;
            }
        }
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

    let window = app.get_webview_window("main");
    let name = match event.id().as_ref() {
        QUIT_ID => return app.exit(0),
        CLOSE_WINDOW_ID => {
            if let Some(window) = window {
                let _ = window.close();
            }
            return;
        }
        // A hidden window or one behind a file dialog keeps its tabs.
        CLOSE_TAB_ID if window.is_none_or(|window| !window.is_focused().unwrap_or(true)) => return,
        CLOSE_TAB_ID => "menu:close-tab",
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
