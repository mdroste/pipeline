// Window-wide commands from the keyboard and the macOS menu bar: Search,
// New conversation, Settings, Keyboard shortcuts in Help, and (outside macOS,
// where the View menu has it) the sidebar toggle. Keys come from shortcuts.ts so that every hint matches.
// A key another handler already took, or one pressed while a dialog is open,
// does nothing here; Search alone may close its own dialog. On macOS the menu
// item fires too unless the page took the key, so a menu event right after a
// handled key is ignored.

import { useEffect, useRef } from "react";
import { listen } from "@tauri-apps/api/event";
import { isMac } from "../../lib/platform";
import { MENU_ECHO_MS, dialogOpen } from "./historyNavigation";

export type AppCommand =
  "search" | "newConversation" | "settings" | "toggleSidebar" | "shortcuts";

type KeyFields = Pick<
  KeyboardEvent,
  "key" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey"
> & { getModifierState?: (key: string) => boolean };

/** The command a key press asks for on this platform, or null. */
export function commandForKey(
  event: KeyFields,
  mac = isMac,
): AppCommand | null {
  const key = event.key.toLowerCase();
  // AltGr types characters on many layouts and reports Ctrl+Alt.
  if (event.getModifierState?.("AltGraph")) return null;
  if (
    !mac &&
    key === "s" &&
    event.ctrlKey &&
    event.altKey &&
    !event.shiftKey &&
    !event.metaKey
  )
    return "toggleSidebar";
  if (event.altKey) return null;
  // "/" needs Shift on some layouts, so Shift doesn't stop it.
  if (
    key === "/" &&
    (mac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey)
  )
    return "shortcuts";
  if (event.shiftKey) return null;
  // Search has always answered to either modifier; Shift+Mod+K is the
  // editor's delete-line and is left alone above.
  if (key === "k" && (event.metaKey || event.ctrlKey)) return "search";
  const mod = mac
    ? event.metaKey && !event.ctrlKey
    : event.ctrlKey && !event.metaKey;
  if (!mod) return null;
  if (key === "n") return "newConversation";
  if (key === ",") return "settings";
  return null;
}

export interface AppShortcutHandlers {
  /** Whether the Search dialog is open, so its key can close it. */
  searchOpen: boolean;
  toggleSearch: () => void;
  newConversation: () => void;
  openSettings: () => void;
  toggleSidebar: () => void;
  /** Help → Keyboard shortcuts. */
  openShortcuts: () => void;
}

/** Mount once in the app shell. */
export function useAppShortcuts(handlers: AppShortcutHandlers) {
  const current = useRef(handlers);
  useEffect(() => {
    current.current = handlers;
  });
  useEffect(() => {
    const lastKey: Partial<Record<AppCommand, number>> = {};
    const run = (command: AppCommand) => {
      const actions = current.current;
      if (command === "search") actions.toggleSearch();
      else if (command === "newConversation") actions.newConversation();
      else if (command === "settings") actions.openSettings();
      else if (command === "shortcuts") actions.openShortcuts();
      else actions.toggleSidebar();
    };
    const onKey = (event: KeyboardEvent) => {
      const command = commandForKey(event);
      if (!command || event.defaultPrevented) return;
      // Another modal owns its keyboard; Search may close itself.
      if (dialogOpen() && !(command === "search" && current.current.searchOpen))
        return;
      event.preventDefault();
      lastKey[command] = Date.now();
      run(command);
    };
    const fromMenu = (command: AppCommand) => () => {
      if (Date.now() - (lastKey[command] ?? 0) < MENU_ECHO_MS || dialogOpen())
        return;
      run(command);
    };
    window.addEventListener("keydown", onKey);
    const menu = isMac
      ? [
          listen("menu:new-conversation", fromMenu("newConversation")),
          listen("menu:open-settings", fromMenu("settings")),
        ].map((registration) => registration.catch(() => undefined))
      : [];
    return () => {
      window.removeEventListener("keydown", onKey);
      for (const registration of menu)
        void registration.then((unlisten) => unlisten?.());
    };
  }, []);
}
