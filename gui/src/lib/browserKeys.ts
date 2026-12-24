// WebView2 keeps the browser's own keys: F5 and Ctrl+R reload the page, and
// everything not yet saved in a form goes with it; Ctrl+P prints it, Ctrl+J
// opens downloads, and Ctrl+U its source. The context menu leaves the same
// commands out (nativeContextMenu.ts). The app uses some of these keys, such
// as Ctrl+P in Files, so this only stops what no handler has taken.

import { isMac } from "./platform";

const BROWSER_KEYS = new Set(["r", "p", "j", "u"]);

function isBrowserKey(event: KeyboardEvent): boolean {
  if (event.key === "F5") return true;
  if (!event.ctrlKey || event.altKey || event.metaKey) return false;
  // The webview goes by the key's position on layouts without Latin letters.
  const letter = /^[a-z]$/i.test(event.key) ? event.key : event.code.slice(3);
  return BROWSER_KEYS.has(letter.toLowerCase());
}

/**
 * Stops the webview's reload, print, downloads, and source keys on Windows
 * and Linux. Development builds keep them, so a page can still be reloaded.
 */
export function installBrowserKeyFilter(
  target: Window = window,
  active: boolean = !isMac && !import.meta.env.DEV,
): () => void {
  if (!active) return () => undefined;
  const stop = (event: KeyboardEvent) => {
    target.removeEventListener("keydown", stop);
    if (isBrowserKey(event)) event.preventDefault();
  };
  // The window hears a key first on its way down and last on its way up.
  // Adding `stop` on the way down puts it after every handler already there.
  const onKey = (event: KeyboardEvent) => {
    target.removeEventListener("keydown", stop);
    if (isBrowserKey(event)) target.addEventListener("keydown", stop);
  };
  target.addEventListener("keydown", onKey, true);
  return () => {
    target.removeEventListener("keydown", onKey, true);
    target.removeEventListener("keydown", stop);
  };
}
