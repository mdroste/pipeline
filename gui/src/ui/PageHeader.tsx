import type { ReactNode } from "react";
import "./page.css";

/** The one page header, inside a `.ui-page` container: the page's name, one
 * line on what it is for, and at most one main action (put others in a "⋯"
 * menu beside it). The sidebar already shows the product name, so a page
 * header never repeats it.
 *
 * The title is 20px on every page; the variants differ only in layout.
 * "compact" puts the title, description and action on one line, for pages
 * that list things, as Automations does; "standard" puts the description
 * under the title; "workspace" adds a hairline, for a page that fills its
 * height with panes. "large" is the one other size, 24px: it is for Home, and
 * nothing else asks for it. A page title that PageHeader can't draw takes
 * .ui-workspace-title, with --large only for a project's name on Overview. */
export default function PageHeader({
  title,
  context,
  description,
  action,
  variant = "standard",
}: {
  title: string;
  context?: ReactNode;
  description?: string;
  action?: ReactNode;
  variant?: "standard" | "compact" | "workspace" | "large";
}) {
  return (
    <header className={`ui-page-header ui-page-header--${variant}`}>
      <div className="ui-page-identity">
        <h1>{title}</h1>
        {description && <p className="ui-page-description">{description}</p>}
        {context && <div className="ui-page-context">{context}</div>}
      </div>
      {action && <div className="ui-page-actions">{action}</div>}
    </header>
  );
}
