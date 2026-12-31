import type { ReactNode } from "react";
import "./page.css";
/** Compact identity for a pane inside a page; page titles use PageHeader. */
export default function PaneHeader({
  title,
  actions,
  children,
  id,
  focusable = false,
}: {
  title: string;
  actions?: ReactNode;
  children?: ReactNode;
  id?: string;
  /** Lets script move focus to the title, as when a list opens the pane. */
  focusable?: boolean;
}) {
  return (
    <header className="ui-pane-header">
      <div className="ui-pane-header-row">
        <h2 id={id} tabIndex={focusable ? -1 : undefined}>
          {title}
        </h2>
        {actions && <div className="ui-pane-actions">{actions}</div>}
      </div>
      {children}
    </header>
  );
}
