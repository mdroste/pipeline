import { useSyncExternalStore } from "react";

export type NavRailMode = "auto" | "expanded" | "collapsed";
export const NAV_RAIL_MODES = [
  { value: "auto", label: "Automatic" },
  { value: "expanded", label: "Expanded" },
  { value: "collapsed", label: "Icons" },
] as const;
const KEY = "pipeline.ui.navRailMode";
const listeners = new Set<() => void>();
/** A choice storage refused; it still applies until the app reloads. */
let unsaved: NavRailMode | null = null;
export function readNavRailMode(): NavRailMode {
  if (unsaved) return unsaved;
  try {
    const stored = localStorage.getItem(KEY);
    if (stored === "expanded" || stored === "collapsed" || stored === "auto")
      return stored;
    return localStorage.getItem("pipeline.ui.navRailCollapsed") === "true"
      ? "collapsed"
      : "auto";
  } catch {
    return "auto";
  }
}
/** Applies the mode, then throws if it could not be remembered. */
export function saveNavRailMode(mode: NavRailMode) {
  try {
    localStorage.setItem(KEY, mode);
    unsaved = null;
  } catch (error) {
    unsaved = mode;
    throw error;
  } finally {
    listeners.forEach((listener) => listener());
  }
}
function subscribe(listener: () => void) {
  listeners.add(listener);
  const changed = (event: StorageEvent) => {
    if (event.key !== KEY && event.key !== null) return;
    unsaved = null;
    listener();
  };
  window.addEventListener("storage", changed);
  return () => {
    listeners.delete(listener);
    window.removeEventListener("storage", changed);
  };
}
export const useNavRailMode = () =>
  useSyncExternalStore(subscribe, readNavRailMode, () => "auto" as const);
