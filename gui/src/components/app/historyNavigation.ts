// Back and Forward for the whole window. The router tracks where this session
// stands in its history; this module reads that position and steps through it
// from the keyboard, the mouse's side buttons, and the macOS View menu; there
// are no on-screen buttons. Keys pressed in a text field, editor, or open
// dialog stay there: they neither navigate nor reach the menu.

import { useEffect } from "react";
import { listenNative } from "../../lib/nativeEvents";
import { isMac } from "../../lib/platform";
import { router } from "../../lib/router";

/** Help and tooltips name these keys from shortcuts.ts. */
export type HistoryStep = "back" | "forward";

function stepHistory(step: HistoryStep) {
  if (step === "back") router.back();
  else router.forward();
}

/** The step a key press asks for: ⌘[ and ⌘] on macOS, Alt+← and Alt+→ elsewhere. */
export function historyStepForKey(
  event: Pick<
    KeyboardEvent,
    "key" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey"
  >,
  mac = isMac,
): HistoryStep | null {
  const { key, metaKey, ctrlKey, altKey, shiftKey } = event;
  if (shiftKey || ctrlKey || (mac ? altKey || !metaKey : metaKey || !altKey))
    return null;
  if (key === (mac ? "[" : "ArrowLeft")) return "back";
  if (key === (mac ? "]" : "ArrowRight")) return "forward";
  return null;
}

const TYPING =
  'input, textarea, select, [contenteditable]:not([contenteditable="false"]), .cm-editor';

const typingIn = (target: EventTarget | null) =>
  target instanceof Element && target.closest(TYPING) !== null;

export const dialogOpen = () =>
  document.querySelector('[aria-modal="true"], dialog[open]') !== null;

/** A menu event this soon after a handled key is that key, not a second step. */
export const MENU_ECHO_MS = 400;

/** Keyboard, mouse, and menu routes to Back and Forward. Mount once. */
export function useHistoryShortcuts() {
  useEffect(() => {
    let lastKeyStep = 0;
    const onKey = (event: KeyboardEvent) => {
      const step = historyStepForKey(event);
      // An editor that uses the key, such as CodeMirror's outdent, handled it.
      if (!step || event.defaultPrevented) return;
      // Taken either way, so the View menu does not step from a text field.
      event.preventDefault();
      if (typingIn(event.target) || dialogOpen()) return;
      lastKeyStep = Date.now();
      stepHistory(step);
    };
    // Mouse buttons 3 and 4. The webview may step on its own on release, so
    // both halves of the click are taken.
    const onMouse = (event: MouseEvent) => {
      if (event.button !== 3 && event.button !== 4) return;
      event.preventDefault();
      if (event.type !== "mouseup" || dialogOpen()) return;
      stepHistory(event.button === 3 ? "back" : "forward");
    };
    const fromMenu = (step: HistoryStep) => () => {
      if (Date.now() - lastKeyStep < MENU_ECHO_MS || dialogOpen()) return;
      stepHistory(step);
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("mousedown", onMouse);
    window.addEventListener("mouseup", onMouse);
    const menu = isMac
      ? [
          listenNative("menu:history-back", fromMenu("back")),
          listenNative("menu:history-forward", fromMenu("forward")),
        ].map((registration) => registration.catch(() => undefined))
      : [];
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("mousedown", onMouse);
      window.removeEventListener("mouseup", onMouse);
      for (const registration of menu)
        void registration.then((unlisten) => unlisten?.());
    };
  }, []);
}
