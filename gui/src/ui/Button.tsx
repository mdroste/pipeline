import type { ButtonHTMLAttributes, ReactNode, Ref } from "react";
import Tooltip from "./Tooltip";
import type { Side } from "./anchoredPosition";
import {
  button,
  dangerButton,
  linkButton,
  primaryButton,
  quietButton,
} from "./classes";

/** The one button. New and touched surfaces use this instead of inline
 * utility strings; the variant map matches ui/classes. For a row action in a
 * list of choices (a quiet, full-width button whose label starts at the
 * left), use variant="quiet" align="start" block, and wrap a label with a
 * second line of description in one span. `tooltip` adds an explanation on
 * hover and keyboard focus; use it instead of a native title. */
export default function Button({
  variant = "default",
  size = "md",
  align = "center",
  block = false,
  pressed,
  className = "",
  type = "button",
  tooltip,
  tooltipSide = "top",
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: "default" | "primary" | "danger" | "quiet" | "link";
  /** "sm" in rows, forms and headers; "xs" only in a pane's toolbar. */
  size?: "xs" | "sm" | "md";
  /** Where the label sits; "start" for row actions. */
  align?: "center" | "start";
  /** Fill the width of the container. */
  block?: boolean;
  /** For a button that stays on until it is clicked again: draws the on state
   *  and reports it (aria-pressed). */
  pressed?: boolean;
  /** Shown on hover and keyboard focus; never on a disabled button, which
   *  reports no pointer events, so explain a disabled state in visible text. */
  tooltip?: ReactNode;
  tooltipSide?: Side;
  ref?: Ref<HTMLButtonElement>;
}) {
  const base =
    variant === "primary"
      ? primaryButton
      : variant === "danger"
        ? dangerButton
        : variant === "link"
          ? linkButton
          : variant === "quiet"
            ? quietButton
            : button;
  const modifiers = [
    size === "sm" && "ui-button--sm",
    size === "xs" && "ui-button--xs",
    align === "start" && "ui-button--start",
    block && "ui-button--block",
    pressed && "ui-button--pressed",
  ]
    .filter(Boolean)
    .join(" ");
  return (
    <Tooltip label={tooltip} side={tooltipSide}>
      <button
        type={type}
        aria-pressed={pressed}
        className={`${base} ${modifiers} ${className}`}
        {...rest}
      />
    </Tooltip>
  );
}
