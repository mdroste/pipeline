import type { ReactNode } from "react";
import {
  destinationHints,
  type WorkspaceDestination,
} from "../../lib/workspaceNavigation";
import "./ProjectPage.css";

/**
 * A project view's scrolling page, with the one header every view uses. The
 * tab in the project header names the view, so the page never repeats that
 * name as a heading: it opens with an optional line on what the view is for
 * on the left and at most one primary action on the right. A view that is a
 * reading or editing pane, such as Tables and figures, draws ui/PaneToolbar
 * instead.
 */
export default function ProjectPage({
  view,
  action,
  children,
}: {
  view: WorkspaceDestination;
  /** The view's single primary action, such as New review. */
  action?: ReactNode;
  children: ReactNode;
}) {
  const hint = destinationHints[view];
  return (
    <div className="project-page">
      <div className="project-page-body">
        {(hint || action) && (
          <div className="project-page-head">
            {hint && <p className="project-page-hint">{hint}</p>}
            {action && <div className="project-page-action">{action}</div>}
          </div>
        )}
        {children}
      </div>
    </div>
  );
}
