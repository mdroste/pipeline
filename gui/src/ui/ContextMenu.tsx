// Right-click menus. A context menu is the action menu of the thing under the
// pointer: the same items as that thing's ⋯ menu, opened at the cursor by a
// right-click, or beside the focused row by the context-menu key or Shift+F10.
// Focus goes back to the row when the menu closes.
import {
  useCallback,
  useRef,
  useState,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
} from "react";
import { keepsNativeMenu } from "../lib/nativeContextMenu";
import { Menu } from "./Menu";
import { FOCUSABLE } from "./Popover";

/** Controls inside a row that take focus from the Tab key. */
const TABBABLE = FOCUSABLE.split(",")
  .map((selector) => `${selector}:not([tabindex='-1'])`)
  .join(",");

/** Whether a key press asks for a context menu. */
export function isContextMenuKey(event: { key: string; shiftKey: boolean }) {
  return event.key === "ContextMenu" || (event.key === "F10" && event.shiftKey);
}

interface Opened<T> {
  target: T;
  /** The cursor, for a right-click; null opens beside the anchor. */
  point: { x: number; y: number } | null;
}

export interface ContextMenuController<T> {
  /** What the open menu is for, or undefined while closed. */
  target: T | undefined;
  point: { x: number; y: number } | null;
  anchor: { current: HTMLElement | null };
  /** Open for `target`. Focus returns to `from` when the menu closes, or to
   *  the first control inside it when `from` takes no focus, such as a row. */
  open: (
    target: T,
    from: HTMLElement,
    point?: { x: number; y: number } | null,
  ) => void;
  close: () => void;
  /** A right-click handler that opens the menu for `target`. */
  onContextMenu: (target: T) => (event: MouseEvent<HTMLElement>) => void;
  /** Opens the menu when `event` is the context-menu key; returns whether it did. */
  onMenuKey: (target: T, event: KeyboardEvent<HTMLElement>) => boolean;
}

export function useContextMenu<T>(): ContextMenuController<T> {
  const [opened, setOpened] = useState<Opened<T> | null>(null);
  const anchor = useRef<HTMLElement | null>(null);
  const open = useCallback(
    (
      target: T,
      from: HTMLElement,
      point: { x: number; y: number } | null = null,
    ) => {
      // A row with a roving tabindex takes focus even while it is -1.
      const focusable = from.tabIndex >= 0 || from.hasAttribute("tabindex");
      anchor.current = focusable
        ? from
        : (from.querySelector<HTMLElement>(TABBABLE) ?? from);
      setOpened({ target, point });
    },
    [],
  );
  const close = useCallback(() => setOpened(null), []);
  const onContextMenu = useCallback(
    (target: T) => (event: MouseEvent<HTMLElement>) => {
      // An inner element's menu wins, and text fields and selected text keep
      // the platform's own menu (cut, copy, paste, spelling).
      if (event.defaultPrevented) return;
      if (keepsNativeMenu(event.target, document.getSelection())) return;
      event.preventDefault();
      open(target, event.currentTarget, { x: event.clientX, y: event.clientY });
    },
    [open],
  );
  const onMenuKey = useCallback(
    (target: T, event: KeyboardEvent<HTMLElement>) => {
      if (event.defaultPrevented || !isContextMenuKey(event)) return false;
      event.preventDefault();
      open(target, event.currentTarget);
      return true;
    },
    [open],
  );
  return {
    target: opened?.target,
    point: opened?.point ?? null,
    anchor,
    open,
    close,
    onContextMenu,
    onMenuKey,
  };
}

/** The menu a `useContextMenu` controller opens. Render it once per list. */
export function ContextMenu<T>({
  menu,
  label,
  children,
}: {
  menu: ContextMenuController<T>;
  label: string;
  children: ReactNode;
}) {
  return (
    <Menu
      open={menu.target !== undefined}
      onClose={menu.close}
      anchorRef={menu.anchor}
      anchorPoint={menu.point}
      label={label}
      align={menu.point ? "start" : "end"}
      offset={menu.point ? 2 : undefined}
      closeOnAnchorPress
    >
      {children}
    </Menu>
  );
}
