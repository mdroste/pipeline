import type { ButtonHTMLAttributes, ReactNode, Ref } from "react";
import Tooltip from "./Tooltip";
import type { Side } from "./anchoredPosition";

/**
 * A square button that shows only an icon. Its label is both its accessible
 * name and, unless `tooltip` says otherwise, its tooltip. The focus ring is
 * the shared one from foundations.css.
 *
 * Sizes follow the control heights (.ui-icon-button in foundations.css):
 * "md" matches ui/Button and ui/Select (36px, 32px when compact), "sm"
 * matches their small size (30px), and "xs" is for a pane's toolbar (24px).
 * The button sizes its icon, 16px or 14px in the small ones, so pass
 * <Icon name> alone. The size and color rules have the weight of one element,
 * so a className utility or a feature stylesheet's class wins without
 * !important.
 */
export default function IconButton({
  label,
  tooltip,
  tooltipSide = "top",
  size = "md",
  pressed,
  className = "",
  type = "button",
  children,
  ref,
  ...rest
}: Omit<ButtonHTMLAttributes<HTMLButtonElement>, "aria-label" | "title"> & {
  label: string;
  /** Longer explanation than the label; pass null for no tooltip. */
  tooltip?: ReactNode;
  tooltipSide?: Side;
  size?: "xs" | "sm" | "md";
  /** For a button that stays on until it is clicked again: draws the on state
   *  and reports it (aria-pressed). */
  pressed?: boolean;
  ref?: Ref<HTMLButtonElement>;
}) {
  return (
    <Tooltip label={tooltip === undefined ? label : tooltip} side={tooltipSide}>
      <button
        ref={ref}
        type={type}
        aria-label={label}
        aria-pressed={pressed}
        className={`ui-icon-button ${
          size === "sm"
            ? "ui-icon-button--sm"
            : size === "xs"
              ? "ui-icon-button--xs"
              : ""
        } ${pressed ? "ui-icon-button--pressed" : ""} ${className}`}
        {...rest}
      >
        {children}
      </button>
    </Tooltip>
  );
}
