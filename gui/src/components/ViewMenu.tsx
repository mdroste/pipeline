import { useRef, useState, type ReactNode } from "react";
import Button from "../ui/Button";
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
  size = "sm",
  scope,
  children,
  onReset,
}: {
  label?: string;
  size?: "xs" | "sm";
  scope?: string;
  children?: ReactNode;
  onReset?: () => void;
}) {
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  const sidebar = useNavRailMode();
  const { density } = useAppPreferences();
  const save = (action: () => void) => {
    try {
      action();
    } catch {
      notify("Couldn’t save the view preference.", "error");
    }
  };
  return (
    <>
      <Button
        ref={anchor}
        variant="quiet"
        size={size}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        {label}
        <Icon size="sm" name="chevron-down" />
      </Button>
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
