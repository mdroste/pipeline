import { useRef, useState, type ReactNode, type RefObject } from "react";
import Button from "../ui/Button";
import IconButton from "../ui/IconButton";
import { Menu } from "../ui/Menu";
import { Icon } from "../ui/icons";

/** A "more" button with its action menu. Children are `MenuItem`s. */
export default function WorkspaceMenu({
  label,
  text,
  size,
  children,
  triggerRef,
  disabled = false,
}: {
  label: string;
  text?: string;
  /** To match the controls beside it: "sm" in a row, "xs" in a pane's
   *  toolbar. */
  size?: "xs" | "sm";
  children: ReactNode;
  triggerRef?: RefObject<HTMLButtonElement | null>;
  disabled?: boolean;
}) {
  const ownTrigger = useRef<HTMLButtonElement>(null);
  const trigger = triggerRef ?? ownTrigger;
  const [open, setOpen] = useState(false);
  return (
    <>
      {text ? (
        <Button
          ref={trigger}
          size={size ?? "sm"}
          aria-label={label}
          aria-haspopup="menu"
          aria-expanded={open}
          disabled={disabled}
          onClick={() => setOpen((value) => !value)}
        >
          {text}
        </Button>
      ) : (
        <IconButton
          ref={trigger}
          size={size}
          label={label}
          tooltipSide="bottom"
          aria-haspopup="menu"
          aria-expanded={open}
          disabled={disabled}
          onClick={() => setOpen((value) => !value)}
        >
          <Icon name="more" />
        </IconButton>
      )}
      <Menu
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={trigger}
        label={label}
      >
        {children}
      </Menu>
    </>
  );
}
