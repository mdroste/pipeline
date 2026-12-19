import type { ReactNode } from "react";

/** The one empty state: a short statement of what belongs here and, when the
 * user can act, exactly one way to start. Voice: "No X yet. <Action>." */
export default function EmptyState({
  title,
  description,
  action,
  compact = false,
  icon,
}: {
  title: string;
  description?: string;
  /** A single starting action (a Button or link). */
  action?: ReactNode;
  /** Inline list version for sidebars and small panes. Its action, if any,
   * sits under the text. */
  compact?: boolean;
  icon?: ReactNode;
}) {
  if (compact) {
    const text = (
      <p className="px-1 py-1 text-ui-meta leading-5 text-ink-muted">
        {title}
        {description ? ` ${description}` : ""}
      </p>
    );
    if (!action) return text;
    return (
      <div>
        {text}
        <div className="px-1 pb-1">{action}</div>
      </div>
    );
  }
  return (
    <div className="flex flex-col items-center justify-center gap-2 px-6 py-10 text-center">
      {icon && (
        <span aria-hidden="true" className="text-ink-muted">
          {icon}
        </span>
      )}
      <p className="text-ui-body font-medium text-ink">{title}</p>
      {description && (
        <p className="max-w-sm text-ui-label leading-5 text-ink-muted">
          {description}
        </p>
      )}
      {action && <div className="mt-2">{action}</div>}
    </div>
  );
}
