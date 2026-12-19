import type { ReactNode } from "react";
import useTabList from "../hooks/useTabList";

export interface TabItem<T extends string = string> {
  value: T;
  label: ReactNode;
  disabled?: boolean;
}

/**
 * The one row of tabs, on .ui-tabs, with the current tab's panel below it.
 * Keyboard and naming come from hooks/useTabList: one tab is in the Tab
 * order, Arrow keys, Home and End move between tabs, the current tab
 * controls the panel, and the panel takes the tab's label as its name.
 * "manual" activation waits for Enter or Space, for tabs that load data.
 * Children are the current tab's content. When the tab row and the panel sit
 * in different containers, use useTabList directly. A choice that filters
 * one list in place is a SegmentedControl, not tabs.
 */
export default function Tabs<T extends string = string>({
  label,
  value,
  onChange,
  tabs,
  activation = "automatic",
  className = "",
  panelClassName = "",
  children,
}: {
  /** Accessible name of the tab row, such as "Automation details". */
  label: string;
  value: T;
  onChange: (value: T) => void;
  tabs: readonly TabItem<T>[];
  activation?: "automatic" | "manual";
  className?: string;
  panelClassName?: string;
  children?: ReactNode;
}) {
  const enabled = tabs.filter((tab) => !tab.disabled).map((tab) => tab.value);
  const { tabProps, panelProps } = useTabList(
    enabled,
    value,
    onChange,
    activation,
  );
  const hasPanel = children !== undefined;
  return (
    <>
      <div role="tablist" aria-label={label} className={`ui-tabs ${className}`}>
        {tabs.map((tab) => {
          const props = tabProps(tab.value);
          return (
            <button
              key={tab.value}
              {...props}
              disabled={tab.disabled}
              aria-controls={
                hasPanel && tab.value === value
                  ? props["aria-controls"]
                  : undefined
              }
            >
              {tab.label}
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
