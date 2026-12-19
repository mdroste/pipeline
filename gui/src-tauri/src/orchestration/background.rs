//! One native runtime owns execution even when its window is hidden. The tray
//! icon shows while **Keep running when the window closes** is on, and only then.

/// The tray icon's ID. Kept from earlier versions.
const TRAY: &str = "pipeline-tasks";
/// What the tray icon says while Pipeline keeps running in the background.
const TOOLTIP: &str = "Pipeline — automations keep running while this computer is awake";

/// Removes the tray icon once background running is off, since closing the
/// window then quits Pipeline. The icon goes when its last handle is dropped.
pub fn remove(app: &tauri::AppHandle) {
    drop(app.remove_tray_by_id(TRAY));
}

pub fn install(app: &tauri::AppHandle) -> Result<(), String> {
    if app.tray_by_id(TRAY).is_some() {
        return Ok(());
    }
    let show =
        tauri::menu::MenuItem::with_id(app, "task-show", "Open Pipeline", true, None::<&str>)
            .map_err(super::store::err)?;
    let quit =
        tauri::menu::MenuItem::with_id(app, "task-quit", "Quit Pipeline", true, None::<&str>)
            .map_err(super::store::err)?;
    let menu = tauri::menu::Menu::with_items(app, &[&show, &quit]).map_err(super::store::err)?;
    let mut builder = tauri::tray::TrayIconBuilder::with_id(TRAY)
        .tooltip(TOOLTIP)
        .menu(&menu)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "task-show" => crate::app_close::show_main_window(app),
            "task-quit" => app.exit(0),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app).map_err(super::store::err)?;
    Ok(())
}
