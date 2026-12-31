import { useId, type ReactNode } from "react";
import "./setting-row.css";

/**
 * One setting: its name at the left and a single control (a select, a number,
 * a switch or a button) at the right. Rows stack in a card with a hairline
 * between them, and the control drops under its name where the page is narrow.
 * Text areas, tables and groups of inputs need the full width, so they are
 * fields, not rows.
 *
 * `description` is only for what helps someone choose; the label says the
 * rest. A status that changes in place goes there in its own live region.
 * Pass `controlId` when the control is a single native field, so the name is
 * its label and `${controlId}-help` is its description. Without it, the row
 * groups the control with its description.
 */
export default function SettingRow({
  id,
  label,
  description,
  controlId,
  children,
}: {
  /** A Settings search target, which can take focus. */
  id?: string;
  label: ReactNode;
  description?: ReactNode;
  controlId?: string;
  children: ReactNode;
}) {
  const generated = useId();
  const labelId = `${generated}-label`;
  const descriptionId = `${controlId ?? generated}-help`;
  const grouped = !controlId && Boolean(description);
  return (
    <div
      id={id}
      tabIndex={id ? -1 : undefined}
      role={grouped ? "group" : undefined}
      aria-labelledby={grouped ? labelId : undefined}
      aria-describedby={grouped ? descriptionId : undefined}
      className="ui-setting-row"
    >
      <div className="ui-setting-row-copy">
        {controlId ? (
          <label htmlFor={controlId} className="ui-setting-row-label">
            {label}
          </label>
        ) : (
          <div id={labelId} className="ui-setting-row-label">
            {label}
          </div>
        )}
        {description && (
          <p id={descriptionId} className="ui-setting-row-description">
            {description}
          </p>
        )}
      </div>
      <div className="ui-setting-row-control">{children}</div>
    </div>
  );
}
