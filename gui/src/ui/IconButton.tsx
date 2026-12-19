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
 * matches their small size (30px). Put a 16px icon inside (Icon size="md"),
 * or 14px in dense metadata rows. The size and color rules have the weight
 * of one element, so a className utility or a feature stylesheet's class
 * wins without !important.
 */
export default function IconButton({
  label,
  tooltip,
  tooltipSide = "top",
  size = "md",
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
  size?: "sm" | "md";
  ref?: Ref<HTMLButtonElement>;
}) {
  return (
    <Tooltip label={tooltip === undefined ? label : tooltip} side={tooltipSide}>
      <button
        ref={ref}
        type={type}
        aria-label={label}
        className={`ui-icon-button ${
          size === "sm" ? "ui-icon-button--sm" : ""
        } ${className}`}
        {...rest}
      >
        {children}
      </button>
    </Tooltip>
  );
}
