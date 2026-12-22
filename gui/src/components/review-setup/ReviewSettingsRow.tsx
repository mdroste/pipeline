import type { ReactNode } from "react";
import { Icon } from "../../ui/icons";

interface Props {
  /** The header button's id; the body's id adds "-body". */
  id: string;
  label: string;
  /** The current choice, shown on the closed row. */
  value: ReactNode;
  open: boolean;
  onToggle: () => void;
  children: ReactNode;
}

/** One sub-item of New review's Settings card: its name and current
 *  value on one line, opening in place. The body stays mounted while closed,
 *  so a half-made choice survives closing it. */
export default function ReviewSettingsRow({
  id,
  label,
  value,
  open,
  onToggle,
  children,
}: Props) {
  return (
    <div className="review-settings-row" data-open={open || undefined}>
      <button
        type="button"
        id={id}
        className="review-settings-row-head"
        aria-expanded={open}
        aria-controls={`${id}-body`}
        onClick={onToggle}
      >
        <span className="review-settings-row-label">{label}</span>
        <span className="review-settings-row-value">{value}</span>
        <Icon name="chevron-right" className="h-3.5 w-3.5" />
      </button>
      <div
        id={`${id}-body`}
        role="region"
        aria-labelledby={id}
        className="review-settings-row-body"
        hidden={!open}
      >
        {children}
      </div>
    </div>
  );
}
