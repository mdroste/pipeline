import type { DetailsHTMLAttributes, ReactNode, Ref } from "react";
import { Icon } from "./icons";
import "./fold.css";

/**
 * The one disclosure: a titled section that opens and closes, for setup forms
 * and rarely used tools. It is a native <details>, so its summary is reachable
 * by keyboard, and its contents stay mounted, so a half-filled form survives
 * closing it.
 *
 * Three looks: "line" (a hairline above, its contents indented under the
 * title); "row", one row of a form card, as in Settings, whose contents sit
 * flush so rows can nest; and "quiet", one muted line in running text, such as
 * the work behind an answer. `detail` is the muted value after the title, such as
 * "None" or "2 set".
 *
 * `open` is where it starts. A later change of `open` opens or closes it, and
 * between changes the researcher's own choice stands. For a parent that needs
 * to know, `onToggle` reports each change, including the first when the fold
 * starts open. Script that reveals something inside a fold sets `open` on the
 * element (its `ref`, or its `id` as a Settings search target).
 */
export default function Fold({
  title,
  detail,
  variant = "line",
  open = false,
  onToggle,
  className = "",
  children,
  ...rest
}: Omit<
  DetailsHTMLAttributes<HTMLDetailsElement>,
  "title" | "open" | "onToggle"
> & {
  title: ReactNode;
  detail?: ReactNode;
  variant?: "line" | "row" | "quiet";
  open?: boolean;
  onToggle?: (open: boolean) => void;
  children: ReactNode;
  ref?: Ref<HTMLDetailsElement>;
}) {
  return (
    <details
      {...rest}
      className={`ui-fold ${variant === "line" ? "" : `ui-fold--${variant}`} ${className}`}
      open={open}
      onToggle={onToggle && ((event) => onToggle(event.currentTarget.open))}
    >
      <summary>
        <Icon name="chevron-right" size="sm" />
        <span className="ui-fold-title">{title}</span>
        {detail && <span className="ui-fold-detail">{detail}</span>}
      </summary>
      <div className="ui-fold-body">{children}</div>
    </details>
  );
}
