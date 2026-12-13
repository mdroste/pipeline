import type { ReactNode, Ref } from "react";
import { Icon, type IconName } from "../../ui/icons";
import IconButton from "../../ui/IconButton";

/** A top-level destination. `current` marks this exact page; `active` marks
 *  the section that holds the page when one of its children is current. */
export function NavRow({
  icon,
  label,
  current = false,
  active = false,
  disabled,
  onClick,
  suffix,
  title,
  expanded,
  "data-review-tour": reviewTour,
}: {
  icon: IconName;
  label: string;
  current?: boolean;
  active?: boolean;
  disabled?: boolean;
  onClick: () => void;
  suffix?: ReactNode;
  title?: string;
  expanded?: boolean;
  "data-review-tour"?: string;
}) {
  return (
    <button
      type="button"
      className="nav-row"
      aria-current={current ? "page" : undefined}
      aria-expanded={expanded}
      data-active={active || undefined}
      data-review-tour={reviewTour}
      disabled={disabled}
      onClick={onClick}
      title={title ?? label}
    >
      <Icon name={icon} />
      <span className="nav-row-label">{label}</span>
      {suffix}
    </button>
  );
}

/** The entire row toggles the section. Only its children open pages. */
export function NavGroup({
  label,
  open,
  onToggle,
  suffix,
  children,
  ...row
}: Omit<Parameters<typeof NavRow>[0], "onClick" | "expanded" | "current"> & {
  open: boolean;
  onToggle: () => void;
  children: ReactNode;
}) {
  return (
    <div>
      <NavRow
        label={label}
        {...row}
        onClick={onToggle}
        expanded={open}
        suffix={
          <>
            {suffix}
            <Icon name="chevron-down" className="nav-chevron h-3.5 w-3.5" />
          </>
        }
      />
      {open && (
        <div className="nav-children" role="group" aria-label={label}>
          {children}
        </div>
      )}
    </div>
  );
}

export function NavChild({
  label,
  current = false,
  strong = false,
  quiet = false,
  disabled,
  onClick,
  suffix,
  title,
  ariaLabel,
  ref,
  ...rest
}: {
  label: string;
  onFocus?: () => void;
  onPointerEnter?: () => void;
  current?: boolean;
  strong?: boolean;
  quiet?: boolean;
  disabled?: boolean;
  onClick: () => void;
  suffix?: ReactNode;
  title?: string;
  /** Says what a row does when its label only names where it is. */
  ariaLabel?: string;
  ref?: Ref<HTMLButtonElement>;
  "aria-haspopup"?: "menu";
  "aria-expanded"?: boolean;
}) {
  return (
    <button
      {...rest}
      ref={ref}
      type="button"
      className="nav-child"
      aria-label={ariaLabel}
      aria-current={current ? "page" : undefined}
      data-strong={strong || undefined}
      data-quiet={quiet || undefined}
      disabled={disabled}
      onClick={onClick}
      title={title ?? label}
    >
      <span className="nav-row-label">{label}</span>
      {suffix}
    </button>
  );
}

/** One destination in the icon rail. Its name appears as a tooltip. */
export function NavIcon({
  icon,
  label,
  tooltip,
  current = false,
  active = false,
  primary = false,
  children,
  ref,
  ...rest
}: {
  icon: IconName;
  label: string;
  tooltip?: string;
  current?: boolean;
  active?: boolean;
  primary?: boolean;
  disabled?: boolean;
  children?: ReactNode;
  ref?: Ref<HTMLButtonElement>;
  onClick: () => void;
  "aria-expanded"?: boolean;
  "aria-haspopup"?: "menu" | "dialog";
}) {
  return (
    <IconButton
      {...rest}
      ref={ref}
      label={label}
      tooltip={tooltip}
      tooltipSide="right"
      aria-current={current ? "page" : undefined}
      data-active={active || undefined}
      data-primary={primary || undefined}
      className="nav-icon relative"
    >
      <Icon name={icon} />
      {children}
    </IconButton>
  );
}
