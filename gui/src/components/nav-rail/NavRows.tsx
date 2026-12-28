import { useId, type PointerEvent, type ReactNode, type Ref } from "react";
import { Icon, type IconName } from "../../ui/icons";
import IconButton from "../../ui/IconButton";
import Tooltip from "../../ui/Tooltip";

/** Shows a row's full label as a native tooltip only while the label is cut
 *  off, so an unclipped row never repeats its own visible text. */
function titleWhenTruncated(event: PointerEvent<HTMLButtonElement>) {
  const row = event.currentTarget;
  const label = row.querySelector<HTMLElement>(".nav-row-label");
  if (label && label.scrollWidth > label.clientWidth)
    row.title = label.textContent ?? "";
  else row.removeAttribute("title");
}

/** A top-level destination. `current` marks this exact page; `active` marks
 *  the section that holds the page when one of its children is current.
 *  `tooltip` adds a hint, such as the row's keyboard shortcut. */
export function NavRow({
  icon,
  label,
  current = false,
  active = false,
  disabled,
  onClick,
  suffix,
  title,
  tooltip,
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
  tooltip?: string;
  expanded?: boolean;
  "data-review-tour"?: string;
}) {
  const row = (
    <button
      type="button"
      className="nav-row"
      aria-current={current ? "page" : undefined}
      aria-expanded={expanded}
      data-active={active || undefined}
      data-review-tour={reviewTour}
      disabled={disabled}
      onClick={onClick}
      onPointerEnter={tooltip || title ? undefined : titleWhenTruncated}
      title={tooltip ? undefined : title}
    >
      <Icon name={icon} />
      <span className="nav-row-label">{label}</span>
      {suffix}
    </button>
  );
  return tooltip ? <Tooltip label={tooltip}>{row}</Tooltip> : row;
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

/**
 * Specific things below a section's pages, such as recent projects: a small
 * caption, then rows that each start with a mark saying what kind of thing
 * they are. Pages stay plain rows above it. Leave the band out when it would
 * be empty.
 */
export function NavBand({
  label,
  children,
}: {
  label: string;
  children: ReactNode;
}) {
  const id = useId();
  return (
    <div className="nav-band" role="group" aria-labelledby={id}>
      <div id={id} className="nav-label">
        {label}
      </div>
      {children}
    </div>
  );
}

/** A thing's mark in a NavBand: the icon of its kind, or its live status. */
export function NavMark({
  icon,
  children,
}: {
  icon?: IconName;
  children?: ReactNode;
}) {
  return (
    <span className="nav-mark" aria-hidden={icon ? true : undefined}>
      {icon ? <Icon name={icon} /> : children}
    </span>
  );
}

export function NavChild({
  label,
  current = false,
  strong = false,
  quiet = false,
  disabled,
  onClick,
  leading,
  suffix,
  title,
  ariaLabel,
  ref,
  onPointerEnter,
  ...rest
}: {
  label: string;
  onFocus?: () => void;
  onPointerEnter?: () => void;
  /** `true` marks the page on screen; `"open"` marks something open beside
   *  it, such as the conversation next to a project view. */
  current?: boolean | "open";
  strong?: boolean;
  quiet?: boolean;
  disabled?: boolean;
  onClick: () => void;
  /** The mark of a specific thing in a NavBand, before its name. */
  leading?: ReactNode;
  suffix?: ReactNode;
  /** Text beyond the label, such as a folder path. Without it the full label
   *  shows only when it is cut off. */
  title?: string;
  /** Says what a row does when its label only names where it is. */
  ariaLabel?: string;
  ref?: Ref<HTMLButtonElement>;
  onContextMenu?: React.MouseEventHandler<HTMLButtonElement>;
  onKeyDown?: React.KeyboardEventHandler<HTMLButtonElement>;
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
      aria-current={current === "open" ? "true" : current ? "page" : undefined}
      data-strong={strong || undefined}
      data-quiet={quiet || undefined}
      disabled={disabled}
      onClick={onClick}
      onPointerEnter={(event) => {
        if (!title) titleWhenTruncated(event);
        onPointerEnter?.();
      }}
      title={title}
    >
      {leading}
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
