import {
  Fragment,
  createContext,
  isValidElement,
  useContext,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
} from "react";
import Popover from "./Popover";
import { moveFocusInList } from "./listKeys";
import { Icon } from "./icons";
import type { Align, Side } from "./anchoredPosition";

const MenuContext = createContext<{ close: () => void } | null>(null);
const ITEMS = '[role^="menuitem"]:not(:disabled)';

/**
 * The one action menu: arrow keys, Home/End and type-ahead move between
 * items; choosing an item closes the menu and returns focus to its trigger.
 */
export function Menu({
  open,
  onClose,
  anchorRef,
  label,
  side = "bottom",
  align = "end",
  width,
  id,
  anchorPoint,
  offset,
  closeOnAnchorPress,
  children,
}: {
  open: boolean;
  onClose: () => void;
  anchorRef: RefObject<HTMLElement | null>;
  label: string;
  side?: Side;
  align?: Align;
  width?: number;
  id?: string;
  /** Open at a window point, for a right-click (see ContextMenu). */
  anchorPoint?: { x: number; y: number } | null;
  offset?: number;
  closeOnAnchorPress?: boolean;
  children: ReactNode;
}) {
  const parent = useContext(MenuContext);
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    // Nested menus use portals. Only the focused menu handles navigation.
    if (parent) {
      event.stopPropagation();
      if (event.key === "ArrowLeft") {
        event.preventDefault();
        anchorRef.current?.focus();
        onClose();
        return;
      }
    }
    moveFocusInList(event, ITEMS, true);
  };
  return (
    <Popover
      open={open}
      onClose={onClose}
      anchorRef={anchorRef}
      label={label}
      role="menu"
      side={side}
      align={align}
      width={width}
      id={id}
      anchorPoint={anchorPoint}
      offset={offset}
      closeOnAnchorPress={closeOnAnchorPress}
      closeOnFocusOut
      className="ui-dropdown-menu min-w-[200px]"
      onKeyDown={onKeyDown}
    >
      <MenuContext.Provider
        value={{
          close: () => {
            if (parent) parent.close();
            else anchorRef.current?.focus();
            onClose();
          },
        }}
      >
        {children}
      </MenuContext.Provider>
    </Popover>
  );
}

/** Keep the parent menu open until a choice is made in the child. */
export function Submenu({
  label,
  children,
}: {
  label: string;
  children: ReactNode;
}) {
  const anchor = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        ref={anchor}
        type="button"
        role="menuitem"
        aria-haspopup="menu"
        aria-expanded={open}
        className="ui-dropdown-item flex w-full items-center justify-between text-left text-ink"
        onClick={() => setOpen(!open)}
        onKeyDown={(event) => {
          if (event.key === "ArrowRight") {
            event.preventDefault();
            setOpen(true);
          }
        }}
      >
        <span>{label}</span>
        <Icon name="chevron-right" className="h-4 w-4" />
      </button>
      <Menu
        open={open}
        onClose={() => setOpen(false)}
        label={label}
        anchorRef={anchor}
        side="right"
        align="start"
      >
        {children}
      </Menu>
    </>
  );
}

export function MenuItem({
  onFocus,
  onPointerEnter,
  onSelect,
  icon,
  description,
  checked,
  disabled = false,
  danger = false,
  keepOpen = false,
  shortcut,
  children,
}: {
  onFocus?: () => void;
  onPointerEnter?: () => void;
  onSelect?: () => void;
  icon?: ReactNode;
  description?: ReactNode;
  /** A key hint shown at the right, such as F2 or Del. */
  shortcut?: string;
  /** Present for a one-of-many choice; renders a check on the chosen item. */
  checked?: boolean;
  disabled?: boolean;
  danger?: boolean;
  /** Leave the menu open, for items that open a further view. */
  keepOpen?: boolean;
  children: ReactNode;
}) {
  const menu = useContext(MenuContext);
  return (
    <button
      type="button"
      onFocus={onFocus}
      onPointerEnter={onPointerEnter}
      role={checked === undefined ? "menuitem" : "menuitemradio"}
      aria-checked={checked}
      disabled={disabled}
      data-label={typeof children === "string" ? children : undefined}
      onClick={() => {
        onSelect?.();
        if (!keepOpen) menu?.close();
      }}
      className={`ui-dropdown-item flex w-full items-start gap-2.5 text-left disabled:opacity-40 ${
        danger ? "text-danger" : "text-ink"
      }`}
    >
      {icon !== undefined && (
        <span
          className={`mt-px flex h-[18px] w-[18px] shrink-0 items-center justify-center ${danger ? "text-danger" : "text-ink-muted"}`}
        >
          {icon}
        </span>
      )}
      <span className="min-w-0 flex-1">
        <span className="block whitespace-normal break-words">{children}</span>
        {description && (
          <span className="mt-0.5 block text-ui-meta text-ink-muted">
            {description}
          </span>
        )}
      </span>
      {shortcut && (
        // A hint only: the keys work on the row, not in the menu, and the
        // item's name stays the action alone.
        <kbd
          aria-hidden="true"
          className="ml-3 mt-px shrink-0 font-sans text-ui-meta text-ink-muted"
        >
          {shortcut}
        </kbd>
      )}
      {checked !== undefined && (
        <span
          aria-hidden="true"
          className="mt-px h-[18px] w-[18px] shrink-0 text-ink"
        >
          {checked && <Icon name="check" className="h-4 w-4" />}
        </span>
      )}
    </button>
  );
}

export function MenuLabel({ children }: { children: ReactNode }) {
  return (
    <div className="px-2.5 pb-1 pt-1.5 text-ui-meta font-medium text-ink-muted">
      {children}
    </div>
  );
}

export function MenuSeparator() {
  return <div role="separator" className="my-1.5 border-t border-line" />;
}

/** The items of a group, with nested lists flattened and hidden items dropped. */
function groupItems(nodes: ReactNode[]): ReactNode[] {
  return nodes.flatMap((node) =>
    Array.isArray(node)
      ? groupItems(node)
      : node === null ||
          node === undefined ||
          typeof node === "boolean" ||
          node === ""
        ? []
        : [node],
  );
}

/** Item groups in order, with a separator between the groups that have items. */
export function MenuGroups({ groups }: { groups: ReactNode[][] }) {
  const shown = groups.map(groupItems).filter((group) => group.length > 0);
  // Items come from array literals without keys, so each gets a keyed wrapper.
  return (
    <>
      {shown.map((group, index) => (
        <Fragment key={index}>
          {index > 0 && <MenuSeparator />}
          {group.map((item, position) => (
            <Fragment
              key={
                isValidElement(item) && item.key !== null ? item.key : position
              }
            >
              {item}
            </Fragment>
          ))}
        </Fragment>
      ))}
    </>
  );
}
