import { useRef, useState, type ReactNode } from "react";
import { Menu, MenuItem, MenuLabel, MenuSeparator } from "../ui/Menu";
import { Icon } from "../ui/icons";
import {
  NAV_RAIL_MODES,
  saveNavRailMode,
  useNavRailMode,
} from "../lib/navRailPreferences";
import { saveAppPreferences, useAppPreferences } from "../lib/appPreferences";
import { notify } from "./DialogService";

/** Presentation only: local pane choices and global display defaults share one menu. */
export default function ViewMenu({
  label = "View",
  scope,
  children,
  onReset,
  className = "",
}: {
  label?: string;
  scope?: string;
  children?: ReactNode;
  onReset?: () => void;
  className?: string;
}) {
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  const sidebar = useNavRailMode();
  const { density } = useAppPreferences();
  const save = (action: () => void) => {
    try {
      action();
    } catch {
      notify("Could not save the view preference.");
    }
  };
  return (
    <>
      <button
        ref={anchor}
        type="button"
        className={`ui-button ui-button--quiet ui-button--sm ${className}`}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        {label}
        <Icon name="chevron-down" className="h-3.5 w-3.5" />
      </button>
      <Menu
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={anchor}
        label={label}
        width={260}
      >
        {children && (
          <>
            <MenuLabel>{scope ?? "This view"}</MenuLabel>
            {children}
            {onReset && <MenuItem onSelect={onReset}>Reset layout</MenuItem>}
            <MenuSeparator />
          </>
        )}
        <MenuLabel>Sidebar · all pages</MenuLabel>
        <div role="group" aria-label="Sidebar">
          {NAV_RAIL_MODES.map(({ value, label: name }) => (
            <MenuItem
              key={value}
              checked={sidebar === value}
              onSelect={() => save(() => saveNavRailMode(value))}
            >
              {name}
            </MenuItem>
          ))}
        </div>
        <MenuSeparator />
        <MenuLabel>Spacing · all pages</MenuLabel>
        <div role="group" aria-label="Spacing">
          {(["comfortable", "compact"] as const).map((value) => (
            <MenuItem
              key={value}
              checked={density === value}
              onSelect={() =>
                save(() => saveAppPreferences({ density: value }))
              }
            >
              {value === "compact" ? "Compact" : "Comfortable"}
            </MenuItem>
          ))}
        </div>
        {!children && (
          <>
            <MenuSeparator />
            <MenuItem
              onSelect={() =>
                save(() => {
                  saveNavRailMode("auto");
                  saveAppPreferences({ density: "comfortable" });
                })
              }
            >
              Reset view defaults
            </MenuItem>
          </>
        )}
      </Menu>
    </>
  );
}
