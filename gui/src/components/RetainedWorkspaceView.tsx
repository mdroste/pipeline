import { useRef, type ReactNode } from "react";
import ErrorBoundary from "./ErrorBoundary";

/**
 * Load a destination on first visit, then retain its local drafts while hidden.
 * A view that keeps saved records of its own reloads them on each return with
 * useReopenCount; drafts live in separate state and survive that. A view that
 * fails shows the error in its own place, so the tabs and panes around it keep
 * working, and leaving and returning tries it again.
 */
export default function RetainedWorkspaceView({
  active,
  children,
}: {
  active: boolean;
  children: ReactNode;
}) {
  const visited = useRef(false);
  if (active) visited.current = true;
  return visited.current ? (
    <div hidden={!active} className="workspace-retained-view">
      <ErrorBoundary nested resetOn={active}>
        {children}
      </ErrorBoundary>
    </div>
  ) : null;
}
