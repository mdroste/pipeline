import type { ReactNode } from "react";
import "./page.css";

/** The one page header, inside a `.ui-page` container: the page's name, one
 * line on what it is for, and at most one main action. The sidebar already
 * shows the product name, so a page header never repeats it. */
export default function PageHeader({
  title,
  id,
  context,
  description,
  action,
  variant = "standard",
  level = 1,
}: {
  title: string;
  id?: string;
  context?: ReactNode;
  description?: string;
  action?: ReactNode;
  variant?: "standard" | "compact" | "workspace";
  level?: 1 | 2;
}) {
  const Heading = level === 1 ? "h1" : "h2";
  return (
    <header className={`ui-page-header ui-page-header--${variant}`}>
      <div className="ui-page-identity">
        <Heading id={id}>{title}</Heading>
        {description && <p className="ui-page-description">{description}</p>}
        {context && <div className="ui-page-context">{context}</div>}
      </div>
      {action && <div className="ui-page-actions">{action}</div>}
    </header>
  );
}
