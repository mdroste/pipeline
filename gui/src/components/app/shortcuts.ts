// The window's keyboard shortcuts, named once so that tooltips, menu hints, and
// Help all show the keys this platform uses: ⌘ on macOS and Ctrl elsewhere.
// The handlers live in useAppShortcuts and historyNavigation. Feature panes
// with their own keys describe them with comboLabel and comboAria, so every
// hint reads "⇧⌘↩" on macOS and "Ctrl+Shift+Enter" elsewhere.

import { isMac } from "../../lib/platform";

export const MOD = isMac ? "⌘" : "Ctrl";

export type ShortcutId =
  | "search"
  | "newConversation"
  | "settings"
  | "closeTab"
  | "toggleSidebar"
  | "back"
  | "forward"
  | "previousFile"
  | "nextFile"
  | "shortcuts";

/** Each shortcut's keys on a platform, one key cap per entry. */
export function shortcutKeys(mac = isMac): Record<ShortcutId, string[]> {
  const mod = mac ? "⌘" : "Ctrl";
  return {
    search: [mod, "K"],
    newConversation: [mod, "N"],
    settings: [mod, ","],
    closeTab: [mod, "W"],
    toggleSidebar: mac ? ["⌃", "⌘", "S"] : ["Ctrl", "Alt", "S"],
    back: mac ? ["⌘", "["] : ["Alt", "←"],
    forward: mac ? ["⌘", "]"] : ["Alt", "→"],
    // In Files (useFileHistory). Option with an arrow moves by word in a Mac's
    // editor, so these are the keys Xcode uses.
    previousFile: mac ? ["⌃", "⌘", "←"] : ["Alt", "←"],
    nextFile: mac ? ["⌃", "⌘", "→"] : ["Alt", "→"],
    shortcuts: [mod, "/"],
  };
}

export const SHORTCUT_KEYS = shortcutKeys();

/** Keys as one hint: "⌘K" on macOS, "Ctrl+K" elsewhere. */
export function shortcutLabel(keys: readonly string[], mac = isMac) {
  return keys.join(mac ? "" : "+");
}

/** A shortcut's hint for a tooltip or menu item on this platform. */
export const shortcutHint = (id: ShortcutId) =>
  shortcutLabel(shortcutKeys()[id]);

/** "Search (⌘K)": a control's name with its shortcut, for its tooltip. */
export const withShortcut = (label: string, id: ShortcutId) =>
  `${label} (${shortcutHint(id)})`;

/** A key by role: "mod" is ⌘ on macOS and Ctrl elsewhere. */
export type ComboKey = "mod" | "shift" | "alt" | "ctrl" | "enter" | string;

// macOS lists modifiers as ⌃⌥⇧⌘; other platforms as Ctrl+Alt+Shift.
const MAC_ORDER = ["ctrl", "alt", "shift", "mod"];
const OTHER_ORDER = ["mod", "ctrl", "alt", "shift"];
const MAC_CAPS: Record<string, string> = {
  mod: "⌘",
  ctrl: "⌃",
  alt: "⌥",
  shift: "⇧",
  enter: "↩",
};
const OTHER_CAPS: Record<string, string> = {
  mod: "Ctrl",
  ctrl: "Ctrl",
  alt: "Alt",
  shift: "Shift",
  enter: "Enter",
};
const ARIA_NAMES: Record<string, string> = {
  ctrl: "Control",
  alt: "Alt",
  shift: "Shift",
  enter: "Enter",
};

function ordered(keys: readonly ComboKey[], mac: boolean) {
  const order = mac ? MAC_ORDER : OTHER_ORDER;
  const rank = (key: string) => {
    const index = order.indexOf(key.toLowerCase());
    return index < 0 ? order.length : index;
  };
  return [...keys].sort((a, b) => rank(a) - rank(b));
}

/** A key combination's caps on a platform, modifiers in its usual order. */
function comboKeys(keys: readonly ComboKey[], mac = isMac) {
  const caps = mac ? MAC_CAPS : OTHER_CAPS;
  return ordered(keys, mac).map((key) => caps[key.toLowerCase()] ?? key);
}

/** "⇧⌘↩" on macOS, "Ctrl+Shift+Enter" elsewhere, for a tooltip. */
export const comboLabel = (keys: readonly ComboKey[], mac = isMac) =>
  shortcutLabel(comboKeys(keys, mac), mac);

/** The same combination for `aria-keyshortcuts`: "Meta+Shift+Enter". */
export function comboAria(keys: readonly ComboKey[], mac = isMac) {
  // Modifiers first, in one fixed order on every platform.
  return ordered(keys, false)
    .map((key) => {
      const name = key.toLowerCase();
      if (name === "mod") return mac ? "Meta" : "Control";
      return ARIA_NAMES[name] ?? key;
    })
    .join("+");
}
