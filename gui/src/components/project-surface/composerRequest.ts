// A request from another view, such as Overview's Add menu, to open a list's
// own "new item" form, or from the Checks page to show the citation check's
// settings. The view may not be mounted yet when it is asked, so a request
// waits until the view for that project takes it.
import { useEffect, useRef } from "react";

export type ComposerKind = "note" | "action-item" | "edit" | "citation-check";

const pending = new Set<string>();
const listeners = new Set<(key: string) => void>();
const keyOf = (workspaceId: string, kind: ComposerKind) =>
  `${kind}:${workspaceId}`;

/** Ask a project view to open one of its forms. */
export function requestComposer(workspaceId: string, kind: ComposerKind) {
  const key = keyOf(workspaceId, kind);
  pending.add(key);
  for (const listener of [...listeners]) listener(key);
}

/** Opens the list's form when asked, now or once this list mounts. */
export function useComposerRequest(
  workspaceId: string,
  kind: ComposerKind,
  open: () => void,
  enabled = true,
) {
  const latest = useRef(open);
  latest.current = open;
  useEffect(() => {
    if (!enabled) return;
    const mine = keyOf(workspaceId, kind);
    const take = (key: string) => {
      if (key === mine && pending.delete(key)) latest.current();
    };
    take(mine);
    listeners.add(take);
    return () => {
      listeners.delete(take);
    };
  }, [workspaceId, kind, enabled]);
}
