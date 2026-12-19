// With titleBarStyle: Overlay (macOS), WindowTitleBar sizes the draggable
// strip above the sidebar and content from the native traffic light position.
// Regions marked data-tauri-drag-region="deep" still let controls take clicks.
//
// Windows builds are undecorated (tauri.windows.conf.json), so the sidebar
// extends to the window top there too. WindowControls draws the minimize,
// maximize, and close buttons in the top-right corner, and the window drags
// from the sidebar's top strip and a strip above the main content. The window's
// very top edge stays a native resize handle.
//
// Other platforms keep their native title bars.
export const isMac = navigator.userAgent.includes("Mac");
export const isWindows = navigator.userAgent.includes("Windows");

/** The platform's name for showing a file in its folder. */
export const SHOW_IN_FOLDER = isWindows
  ? "Show in File Explorer"
  : isMac
    ? "Show in Finder"
    : "Show in folder";
/** Where deleted files go on this platform. */
export const SYSTEM_TRASH = isWindows ? "Recycle Bin" : "Trash";
