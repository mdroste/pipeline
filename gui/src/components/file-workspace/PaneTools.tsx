// The one toolbar row and the one ⋯ menu of an open file. FilePane draws both;
// the viewer inside it adds its own controls with ViewerToolbar and its own
// menu items with useViewerMenu, so no viewer draws a second row. A viewer used
// outside Files, such as a PDF in Documents or a plot, has no pane around it
// and gets a row of its own with the same controls.
import {
  createContext,
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import { IconButton, Menu, MenuGroups, PaneToolbar } from "../../ui";
import { Icon } from "../../ui/icons";
import "./paneTools.css";

/**
 * The menu items the viewers in a pane have given it. A store rather than
 * state of the pane: an open menu follows the viewer, and a viewer that
 * redraws never redraws the pane.
 */
export function createViewerMenu() {
  let groups: ReadonlyMap<string, ReactNode[]> = new Map();
  const listeners = new Set<() => void>();
  const change = (next: ReadonlyMap<string, ReactNode[]>) => {
    groups = next;
    for (const listener of listeners) listener();
  };
  return {
    read: () => groups,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    set: (id: string, items: ReactNode[]) =>
      change(new Map(groups).set(id, items)),
    remove(id: string) {
      const next = new Map(groups);
      if (next.delete(id)) change(next);
    },
  };
}
type ViewerMenu = ReturnType<typeof createViewerMenu>;

interface PaneTools {
  /** Where a viewer's controls go in the pane's toolbar, once it is drawn. */
  slot: HTMLElement | null;
  menu: ViewerMenu;
  /** Of every control in the pane's toolbar. */
  size: "xs" | "sm";
}
export const PaneToolsContext = createContext<PaneTools | null>(null);
export const usePaneTools = () => useContext(PaneToolsContext);

/** The size of a viewer's controls: that of the bar they are in. */
export const useViewerControlSize = () => usePaneTools()?.size ?? "sm";
/** The same size for a text field. Whole class names, for Tailwind. */
export const VIEWER_INPUT = {
  xs: "ui-input--xs",
  sm: "ui-input--sm",
} as const;

/**
 * Items a viewer adds to its pane's ⋯ menu, above the pane's own. Start them
 * with a MenuLabel that names what they act on. Outside Files they go nowhere,
 * so a viewer used there passes them to ViewerToolbar instead.
 */
export function useViewerMenu(items: ReactNode[] | undefined) {
  const menu = usePaneTools()?.menu;
  const id = useId();
  useEffect(() => {
    if (items) menu?.set(id, items);
    else menu?.remove(id);
  });
  useEffect(() => () => menu?.remove(id), [menu, id]);
}

/** The groups of a pane's ⋯ menu: its viewer's, then its own. */
export function PaneMenuGroups({
  menu,
  groups,
}: {
  menu: ViewerMenu;
  groups: ReactNode[][];
}) {
  const viewer = useSyncExternalStore(menu.subscribe, menu.read);
  return <MenuGroups groups={[...viewer.values(), ...groups]} />;
}

/** A viewer's controls, in its pane's toolbar or in a row of their own. */
export function ViewerToolbar({
  label,
  menu,
  children,
}: {
  /** Names the group for screen readers, such as "PDF controls". */
  label: string;
  /** What goes under ⋯. */
  menu?: ReactNode[];
  children: ReactNode;
}) {
  const pane = usePaneTools();
  useViewerMenu(menu);
  if (pane)
    return (
      pane.slot &&
      createPortal(
        <div role="group" aria-label={label} className="file-viewer-tools">
          {children}
        </div>,
        pane.slot,
      )
    );
  return (
    <PaneToolbar plain role="group" aria-label={label}>
      {children}
      {menu && <MoreActions items={menu} />}
    </PaneToolbar>
  );
}

function MoreActions({ items }: { items: ReactNode[] }) {
  const button = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  return (
    <>
      <IconButton
        ref={button}
        size="sm"
        label="More actions"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <Icon name="more" />
      </IconButton>
      <Menu
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={button}
        label="More actions"
      >
        <MenuGroups groups={[items]} />
      </Menu>
    </>
  );
}
