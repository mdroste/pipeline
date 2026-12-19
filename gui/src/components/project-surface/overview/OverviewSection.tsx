// Overview's one section shape: a quiet heading, at most a few rows, and a
// "See all" that opens the matching project view (or, where there is none,
// shows the rest in place). Sections never open a modal for their full list.
import type { ReactNode } from "react";
import { Icon, type IconName } from "../../../ui/icons";

/** How many rows a section shows before "See all". */
export const SECTION_ROWS = 3;

export function OverviewSection({
  title,
  label = title,
  count,
  meta,
  actions,
  seeAll,
  className = "",
  children,
}: {
  title: string;
  /** The region's accessible name, when it differs from the heading. */
  label?: string;
  count?: number;
  meta?: ReactNode;
  /** Small secondary actions beside "See all", such as Mark seen. */
  actions?: ReactNode;
  seeAll?: {
    onClick: () => void;
    /** "Show fewer" when the rest is already shown in place. */
    label?: string;
    expanded?: boolean;
  };
  className?: string;
  children: ReactNode;
}) {
  return (
    <section className={`ov-section ${className}`} aria-label={label}>
      <div className="ov-section-head">
        <h2>
          {title}
          {count !== undefined && <span className="ov-count">{count}</span>}
        </h2>
        {meta && <span className="ov-section-meta">{meta}</span>}
        <span className="ov-section-actions">
          {actions}
          {seeAll && (
            <button
              type="button"
              className="ov-see-all"
              aria-expanded={seeAll.expanded}
              onClick={seeAll.onClick}
            >
              {seeAll.label ?? "See all"}
              {!seeAll.label && <Icon name="chevron-right" />}
            </button>
          )}
        </span>
      </div>
      <div className="ov-section-rows">{children}</div>
    </section>
  );
}

/** A row in a section: what it is, then a short fact at the right. */
export function OverviewLine({
  icon,
  text,
  meta,
  tone,
  onClick,
  title,
}: {
  icon?: IconName;
  text: ReactNode;
  meta?: ReactNode;
  /** "attention" colors the fact as a warning, for an item that needs a look. */
  tone?: "attention";
  onClick?: () => void;
  /** The full text, when the row may be cut short. */
  title?: string;
}) {
  const content = (
    <>
      {icon && <Icon name={icon} />}
      <span className="ov-line-text">{text}</span>
      {meta && (
        <span className="ov-line-meta" data-tone={tone}>
          {meta}
        </span>
      )}
    </>
  );
  return onClick ? (
    <button type="button" className="ov-line" title={title} onClick={onClick}>
      {content}
    </button>
  ) : (
    <div className="ov-line" title={title}>
      {content}
    </div>
  );
}
