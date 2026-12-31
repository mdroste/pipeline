// Zoom out, the current zoom with its menu of sizes, and zoom in: the same
// three controls over a PDF and over an image.
import { useId, useRef, useState } from "react";
import {
  Button,
  IconButton,
  Menu,
  MenuGroups,
  MenuItem,
  MenuLabel,
} from "../../ui";
import { Icon } from "../../ui/icons";
import { useViewerControlSize } from "./PaneTools";

export interface ZoomSize {
  label: string;
  chosen: boolean;
  choose: () => void;
}

export default function ZoomControls({
  zoom,
  menuLabel,
  heading,
  sizes,
  onStep,
  disabled = false,
}: {
  /** What the button shows, such as "Fit width" or "125%". */
  zoom: string;
  /** Names the menu for screen readers, such as "PDF zoom". */
  menuLabel: string;
  /** Above the sizes, when they are of something less plain than the zoom. */
  heading?: string;
  /** The sizes in the menu: those that fit the pane, then fixed ones. */
  sizes: ZoomSize[][];
  /** Zooms in (1) or out (-1) by one step. */
  onStep: (direction: number) => void;
  disabled?: boolean;
}) {
  const size = useViewerControlSize();
  const trigger = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const id = useId();
  return (
    <div className="file-zoom">
      <IconButton
        size={size}
        className="file-zoom-step"
        label="Zoom out"
        disabled={disabled}
        onClick={() => onStep(-1)}
      >
        <Icon name="minus" />
      </IconButton>
      <Button
        ref={trigger}
        size={size}
        variant="quiet"
        className="file-zoom-value"
        aria-label={`Zoom: ${zoom}`}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        disabled={disabled}
        onClick={() => setOpen(!open)}
      >
        {zoom}
        <Icon name="chevron-down" />
      </Button>
      <IconButton
        size={size}
        className="file-zoom-step"
        label="Zoom in"
        disabled={disabled}
        onClick={() => onStep(1)}
      >
        <Icon name="plus" />
      </IconButton>
      <Menu
        id={id}
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={trigger}
        label={menuLabel}
        width={200}
      >
        {heading && <MenuLabel>{heading}</MenuLabel>}
        <MenuGroups
          groups={sizes.map((group) =>
            group.map(({ label, chosen, choose }) => (
              <MenuItem key={label} checked={chosen} onSelect={choose}>
                {label}
              </MenuItem>
            )),
          )}
        />
      </Menu>
    </div>
  );
}
