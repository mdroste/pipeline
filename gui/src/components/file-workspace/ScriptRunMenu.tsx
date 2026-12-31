import { useRef, useState } from "react";
import { IconButton, Menu, MenuItem, MenuSeparator } from "../../ui";
import { Icon } from "../../ui/icons";
import { comboLabel } from "../app/shortcuts";
import type { blockAt } from "./scriptTools";

export type ExecuteScript = (scope: Parameters<typeof blockAt>[2]) => void;

/** Only a mounted interactive editor can run a selection or a cell. The
 * saved profile and its settings always refer to the file on disk. */
export default function ScriptRunMenu({
  execute,
  busy,
  dirty,
  onSetup,
  size = "sm",
}: {
  size?: "xs" | "sm";
  execute?: ExecuteScript;
  busy?: boolean;
  dirty?: boolean;
  onSetup?: () => void;
}) {
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  return (
    <>
      <IconButton
        ref={trigger}
        size={size}
        label="Run options"
        tooltipSide="bottom"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <Icon name="chevron-down" size="sm" />
      </IconButton>
      <Menu
        label="Run options"
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={trigger}
        width={286}
      >
        {execute && (
          <>
            <MenuItem
              shortcut={comboLabel(["mod", "enter"])}
              disabled={busy}
              onSelect={() => execute("line")}
            >
              Run selection / line
            </MenuItem>
            <MenuItem
              shortcut={comboLabel(["shift", "enter"])}
              disabled={busy}
              onSelect={() => execute("cell")}
            >
              Run cell
            </MenuItem>
            <MenuItem
              description="Run the editor text in a fresh interpreter and capture plots."
              disabled={busy}
              onSelect={() => execute("all")}
            >
              Run clean
            </MenuItem>
          </>
        )}
        {execute && onSetup && <MenuSeparator />}
        {onSetup && (
          <MenuItem
            disabled={dirty}
            description={
              dirty ? "Save changes to edit run settings." : undefined
            }
            onSelect={onSetup}
          >
            Run settings…
          </MenuItem>
        )}
      </Menu>
    </>
  );
}
