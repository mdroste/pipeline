import { useEffect } from "react";

// The tours mount the app's real screens over the live app, whose window
// listeners still hear Ctrl/Cmd shortcuts (search, save, workflow undo). The
// tours stop those keys at the document, before any app listener. Copy, cut,
// paste and select all keep their default action everywhere, on every
// platform: only the live app is kept from hearing them. Undo and redo act
// only inside a field.

const EDITABLE = "input, textarea, [contenteditable=true]";
/** Outside a field these do nothing or copy the selection. */
const CLIPBOARD = new Set(["a", "c", "v", "x"]);
const EDITING = new Set([...CLIPBOARD, "y", "z"]);

/**
 * The letter a shortcut names. Layouts without Latin letters report their own
 * letter in `key` (Cyrillic on a Russian layout); the key's position then
 * names the shortcut, as it does for the webview's own copy and paste.
 */
function shortcutLetter(event: KeyboardEvent): string {
  if (/^[a-z]$/i.test(event.key)) return event.key.toLowerCase();
  return /^Key[A-Z]$/.test(event.code) ? event.code.slice(3).toLowerCase() : "";
}

function containShortcut(event: KeyboardEvent) {
  if (!event.ctrlKey && !event.metaKey) return;
  const letter = shortcutLetter(event);
  const editable =
    event.target instanceof HTMLElement && event.target.matches(EDITABLE);
  if (editable && EDITING.has(letter)) return;
  if (!CLIPBOARD.has(letter)) event.preventDefault();
  event.stopPropagation();
}

/** Keeps the live app from acting on shortcuts while a tour is open. */
export default function useContainedShortcuts() {
  useEffect(() => {
    document.addEventListener("keydown", containShortcut, true);
    return () => document.removeEventListener("keydown", containShortcut, true);
  }, []);
}
