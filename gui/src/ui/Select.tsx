import {
  Fragment,
  useId,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import Popover from "./Popover";
import Tooltip from "./Tooltip";
import { moveFocusInList } from "./listKeys";
import { Icon } from "./icons";
import type { Align, Side } from "./anchoredPosition";

export interface SelectOption<T extends string = string> {
  value: T;
  label: string;
  description?: string;
  /** Short tag shown beside the label, such as "Default". */
  badge?: string;
  disabled?: boolean;
  /** Heading of the group this option belongs to, like an <optgroup>.
   *  Options of one group must be next to each other. */
  group?: string;
}

/** Consecutive options that share a group heading, in their given order. */
function groupOptions<T extends string>(options: SelectOption<T>[]) {
  const runs: { group?: string; items: SelectOption<T>[] }[] = [];
  for (const option of options) {
    const last = runs[runs.length - 1];
    if (last && last.group === option.group) last.items.push(option);
    else runs.push({ group: option.group, items: [option] });
  }
  return runs;
}

const SIZE_CLASS = {
  xs: "ui-select-trigger--xs gap-1",
  sm: "ui-select-trigger--sm gap-2",
  md: "gap-2",
} as const;

function OptionBadge({ text }: { text?: string }) {
  return text ? <span className="ui-select-badge">{text}</span> : null;
}

/**
 * The one single-choice list. A button shows the current choice and opens a
 * themed list box; it replaces the operating system's select menu. Options
 * can carry a description, a badge, a group heading, or be disabled. Name it
 * with `label`, or with `labelledBy` pointing at a visible label; size="sm"
 * fits dense rows and toolbars. `tooltip` explains the choice on hover and
 * on keyboard focus (never a native title).
 *
 * A native <select> is still right inside virtualized tables and grids,
 * where a portaled list per row would be too heavy; it gets the same closed
 * look from dropdowns.css.
 */
export default function Select<T extends string = string>({
  label,
  labelledBy,
  value,
  options,
  onChange,
  disabled = false,
  placeholder = "Choose…",
  side = "bottom",
  align = "start",
  id,
  size = "md",
  describedBy,
  tooltip,
  tooltipSide = "top",
  className = "",
}: {
  /** Accessible name when no visible label is associated through labelledBy. */
  label?: string;
  labelledBy?: string;
  value: T | "";
  options: SelectOption<T>[];
  onChange: (value: T) => void;
  disabled?: boolean;
  placeholder?: string;
  side?: Side;
  align?: Align;
  id?: string;
  /** "sm" uses the small control height, like ui-button--sm; "xs" is only
   *  for a pane's toolbar. */
  size?: "xs" | "sm" | "md";
  /** Id of help or error text for the choice. */
  describedBy?: string;
  /** Explanation shown on hover and keyboard focus. Keep it the same while
   *  mounted (or always undefined): the trigger is wrapped only when set. */
  tooltip?: ReactNode;
  tooltipSide?: Side;
  className?: string;
}) {
  const trigger = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const listId = useId();
  const selected = options.find((option) => option.value === value);
  const autofocus =
    selected && !selected.disabled
      ? selected.value
      : options.find((option) => !option.disabled)?.value;
  const choose = (option: SelectOption<T>) => {
    if (option.disabled) return;
    setOpen(false);
    trigger.current?.focus();
    if (option.value !== value) onChange(option.value);
  };
  const onListKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      (document.activeElement as HTMLElement | null)?.click();
      return;
    }
    moveFocusInList(event, '[role="option"]:not([aria-disabled="true"])');
  };
  const renderOption = (option: SelectOption<T>) => (
    <div
      key={option.value}
      role="option"
      tabIndex={-1}
      aria-selected={option.value === value}
      aria-disabled={option.disabled || undefined}
      data-label={option.label}
      data-autofocus={option.value === autofocus ? "" : undefined}
      onClick={() => choose(option)}
      className={`ui-dropdown-item flex cursor-default items-start gap-2 ${
        option.disabled ? "opacity-40" : ""
      }`}
    >
      <span className="min-w-0 flex-1">
        <span className="flex min-w-0 items-center gap-2">
          <span className="truncate">{option.label}</span>
          <OptionBadge text={option.badge} />
        </span>
        {option.description && (
          <span className="mt-0.5 block text-ui-meta text-ink-muted">
            {option.description}
          </span>
        )}
      </span>
      {option.value === value && (
        <Icon name="check" className="mt-px h-4 w-4 shrink-0" />
      )}
    </div>
  );
  return (
    <>
      <Tooltip label={tooltip} side={tooltipSide}>
        <button
          ref={trigger}
          id={id}
          type="button"
          role="combobox"
          aria-haspopup="listbox"
          aria-expanded={open}
          aria-controls={open ? listId : undefined}
          aria-label={label}
          aria-labelledby={labelledBy}
          aria-describedby={describedBy}
          disabled={disabled}
          data-value={value}
          onClick={() => setOpen((current) => !current)}
          onKeyDown={(event) => {
            if (event.key === "ArrowDown" || event.key === "ArrowUp") {
              event.preventDefault();
              setOpen(true);
            }
          }}
          className={`ui-select-trigger ${SIZE_CLASS[size]} flex min-w-0 items-center justify-between text-left ${className}`}
        >
          <span className="flex min-w-0 flex-1 items-center gap-2">
            <span
              className={`min-w-0 truncate ${selected ? "" : "text-ink-muted"}`}
            >
              {selected?.label ?? (value || placeholder)}
            </span>
            <OptionBadge text={selected?.badge} />
          </span>
          <Icon
            name="chevron-down"
            className="h-3.5 w-3.5 shrink-0 text-ink-muted"
          />
        </button>
      </Tooltip>
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={trigger}
        label={label ?? "Options"}
        role="listbox"
        side={side}
        align={align}
        width="anchor"
        id={listId}
        closeOnFocusOut
        className="ui-dropdown-menu"
        onKeyDown={onListKeyDown}
      >
        {groupOptions(options).map(({ group, items }, index) =>
          group ? (
            <div key={`${group}-${index}`} role="group" aria-label={group}>
              <div aria-hidden="true" className="ui-select-group">
                {group}
              </div>
              {items.map(renderOption)}
            </div>
          ) : (
            <Fragment key={`options-${index}`}>
              {items.map(renderOption)}
            </Fragment>
          ),
        )}
      </Popover>
    </>
  );
}
