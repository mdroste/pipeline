import type { HTMLAttributes, ReactNode } from "react";
import useTabList from "../hooks/useTabList";

export interface TabItem<T extends string = string> {
  value: T;
  label: ReactNode;
  /** A number after the label, such as how many findings the tab holds. */
  count?: number;
  disabled?: boolean;
  /** Hooks other code finds the tab by, such as a tour's target. */
  data?: Record<`data-${string}`, string>;
}

type TabList<T extends string> = ReturnType<typeof useTabList<T>>;

/**
 * The one row of tabs, on .ui-tabs, with the current tab's panel below it.
 * Keyboard and naming come from hooks/useTabList: one tab is in the Tab
 * order, Arrow keys, Home and End move between tabs, the current tab
 * controls the panel, and the panel takes the tab's label as its name.
 * "manual" activation waits for Enter or Space, for tabs that load data.
 * Children are the current tab's content. When the panels sit in another
 * container, or stay mounted, call useTabList yourself, pass its result as
 * `list` and give each panel its panelProps. A choice that filters one list in
 * place is a SegmentedControl, not tabs.
 *
 * Two looks: "soft" (a filled current tab on a row with its own hairline) and
 * "underline", for the tabs of one open document, on a bar that draws the
 * hairline and scrolls sideways instead of wrapping.
 */
export default function Tabs<T extends string = string>({
  label,
  value,
  onChange,
  list,
  tabs,
  variant = "soft",
  activation = "automatic",
  className = "",
  panelClassName = "",
  children,
  ...rest
}: Omit<HTMLAttributes<HTMLDivElement>, "onChange"> & {
  /** Accessible name of the tab row, such as "Automation details". */
  label: string;
  value: T;
  tabs: readonly TabItem<T>[];
  variant?: "soft" | "underline";
  activation?: "automatic" | "manual";
  panelClassName?: string;
} & (
    | { onChange: (value: T) => void; list?: undefined }
    | { list: TabList<T>; onChange?: undefined }
  )) {
  const enabled = tabs.filter((tab) => !tab.disabled).map((tab) => tab.value);
  const own = useTabList(
    enabled,
    value,
    (next) => onChange?.(next),
    activation,
  );
  const { tabProps, panelProps } = list ?? own;
  const hasPanel = children !== undefined;
  return (
    <>
      <div
        {...rest}
        role="tablist"
        aria-label={label}
        className={`ui-tabs ${variant === "underline" ? "ui-tabs--underline" : ""} ${className}`}
      >
        {tabs.map((tab) => {
          const props = tabProps(tab.value);
          return (
            <button
              key={tab.value}
              {...props}
              {...tab.data}
              disabled={tab.disabled}
              aria-controls={
                list || (hasPanel && tab.value === value)
                  ? props["aria-controls"]
                  : undefined
              }
            >
              {tab.label}
              {tab.count !== undefined && (
                <>
                  {" "}
                  <span className="ui-tab-count">{tab.count}</span>
                </>
              )}
            </button>
          );
        })}
      </div>
      {hasPanel && (
        <div {...panelProps(value)} className={panelClassName}>
          {children}
        </div>
      )}
    </>
  );
}
