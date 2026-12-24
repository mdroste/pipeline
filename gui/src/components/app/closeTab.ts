// ⌘W on macOS and Ctrl+W elsewhere close the tab in use, and the window when
// no tab is open. A pane marks the close button of the tab it shows with
// `data-close-tab`, and this presses that button, so the key closes a tab the
// way a click does and unsaved text is kept the same way. Pressed once too
// often it reaches the window, where useNativeCloseProtection always asks
// before it quits.

import { appEvents } from "../../lib/appEvents";
import { dialogOpen } from "./historyNavigation";

const TAB_CLOSE = "button[data-close-tab]";

// WebKit gives a clicked button or plain text no focus, so the last press
// says which pane is in use when nothing holds the focus.
let pressed: Element | null = null;

/** Remember where the researcher last pressed. Returns the cleanup. */
export function watchPresses(): () => void {
  const onPress = (event: PointerEvent) => {
    pressed = event.target instanceof Element ? event.target : null;
  };
  window.addEventListener("pointerdown", onPress, true);
  return () => window.removeEventListener("pointerdown", onPress, true);
}

function placeInUse(): Element | null {
  const focused = document.activeElement;
  if (focused && focused !== document.body) return focused;
  return pressed?.isConnected ? pressed : null;
}

const onScreen = (button: HTMLElement) =>
  !button.closest("[hidden], [inert]") && button.checkVisibility?.() !== false;

/** The close button of the tab in use: the one nearest to `place`, or else the
 *  open file, then the open conversation. */
export function tabInUse(place: Element | null): HTMLButtonElement | null {
  const buttons = [
    ...document.querySelectorAll<HTMLButtonElement>(TAB_CLOSE),
  ].filter(onScreen);
  const near = (area: Element | null): HTMLButtonElement[] => {
    if (!area) return buttons;
    const inside = buttons.filter((button) => area.contains(button));
    return inside.length ? inside : near(area.parentElement);
  };
  const candidates = near(place);
  return (
    // With two file panes, the one files open into.
    candidates.find((button) => button.closest('[data-focused="true"]')) ??
    candidates.find((button) => button.dataset.closeTab === "file") ??
    candidates[0] ??
    null
  );
}

/** Close the tab in use, or the window. An open dialog, menu, or list keeps
 *  what is behind it as it is. */
export function closeTabOrWindow() {
  const place = placeInUse();
  if (
    dialogOpen() ||
    document.querySelector("[data-ui-popover]") ||
    place?.closest('[role="dialog"]')
  )
    return;
  const tab = tabInUse(place);
  // A tab that can't close now, such as while its context changes, ignores
  // the press as it ignores a click. The window stays open too.
  if (tab) tab.click();
  else appEvents.emit("close-window", {});
}
