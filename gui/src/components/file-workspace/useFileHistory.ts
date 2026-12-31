// The files visited in Files, and the keys that step through them from anywhere
// in it: Control and Command with a left or right arrow on a Mac, Alt with one
// elsewhere. Windows and Linux use the same keys to go back and forward through
// the whole window, which they do once there is no file left to step to.
import { useCallback, useState, type KeyboardEvent } from "react";
import type { FileLocation } from "../../lib/fileLinks";
import { manuscriptPath } from "../../lib/manuscriptReferences";
import { isMac } from "../../lib/platform";
import type { FileVisit } from "./useFileReferences";

export type FileStep = "back" | "forward";

/** The step a key press asks for. Keys pressed in a field stay there. On a Mac,
 *  Option with an arrow steps too, except in an editor, where it moves by word. */
export function fileStepForKey(
  event: Pick<
    globalThis.KeyboardEvent,
    "key" | "altKey" | "ctrlKey" | "metaKey" | "shiftKey" | "target"
  >,
  mac = isMac,
): FileStep | null {
  const { altKey, ctrlKey, metaKey, shiftKey } = event;
  const controlCommand = mac && ctrlKey && metaKey && !altKey;
  if (shiftKey || !(controlCommand || (altKey && !ctrlKey && !metaKey)))
    return null;
  const text =
    mac && altKey ? "input, textarea, .cm-editor" : "input, textarea";
  if (event.target instanceof Element && event.target.closest(text))
    return null;
  if (event.key === "ArrowLeft") return "back";
  if (event.key === "ArrowRight") return "forward";
  return null;
}

export function useFileHistory(
  active: FileLocation | null,
  go: (next: FileVisit) => void,
) {
  const [behind, setBehind] = useState<FileVisit[]>([]);
  const [ahead, setAhead] = useState<FileVisit[]>([]);
  const step = (way: FileStep) => {
    const back = way === "back";
    const source = back ? behind : ahead;
    const next = source[source.length - 1];
    if (!next) return;
    (back ? setBehind : setAhead)(source.slice(0, -1));
    if (active) (back ? setAhead : setBehind)((old) => [...old, active]);
    go(next);
  };
  return {
    back: behind.length ? () => step("back") : undefined,
    forward: ahead.length ? () => step("forward") : undefined,
    /** Opening a file leaves `from` behind; there is nothing ahead any more. */
    leave: useCallback((from: FileVisit | null) => {
      if (from) setBehind((old) => [...old.slice(-99), from]);
      setAhead([]);
    }, []),
    /** The visits follow a renamed file or folder. */
    carry: (rename: (path: string) => string) => {
      const moved = (old: FileVisit[]) =>
        old.map((visit) => ({ ...visit, path: rename(visit.path) }));
      setBehind(moved);
      setAhead(moved);
    },
    onKeyDownCapture: (event: KeyboardEvent<HTMLElement>) => {
      const target = event.target as HTMLElement;
      // Menus and dialogs opened from Files keep their own keys.
      if (!event.currentTarget.contains(target)) return;
      const way = fileStepForKey(event.nativeEvent);
      if (!way) return;
      if (!(way === "back" ? behind : ahead).length) {
        // Control and Command mean nothing else here, so the last file does not
        // hand a tab list or a view switch what it would read as a plain arrow.
        if (event.metaKey) {
          event.preventDefault();
          event.stopPropagation();
        }
        return;
      }
      // A manuscript’s editor goes back itself, closing its reference preview.
      if (
        way === "back" &&
        target.closest(".cm-editor") &&
        manuscriptPath.test(active?.path ?? "")
      )
        return;
      event.preventDefault();
      event.stopPropagation();
      step(way);
    },
  };
}
