// Open conversations as tabs, styled and dragged like open file tabs. Drag a
// tab along the strip to reorder; drag it off the strip to move the whole
// conversation pane to the left, right or bottom of the project.

import { useEffect, useRef, type ReactNode } from "react";
import useTabList from "../../hooks/useTabList";
import useTabReorder from "../file-workspace/useTabReorder";
import type { ConversationTab } from "../../hooks/workspace/useConversationTabs";
import { useDeskDock } from "../deskDock";
import { Icon } from "../../ui/icons";
import WorkStatus from "../../ui/WorkStatus";
import {
  ContextMenu,
  MenuGroups,
  MenuItem,
  MenuSeparator,
  useContextMenu,
} from "../../ui";
import { isMac } from "../../lib/platform";
import "../file-workspace/files.css";
import "./ConversationTabs.css";

export default function ConversationTabs({
  tabs,
  active,
  working,
  running,
  disabled,
  onSelect,
  onClose,
  onMove,
  conversationItems,
}: {
  tabs: readonly ConversationTab[];
  active: string | null;
  /** The active conversation is replying. */
  working: boolean;
  /** Other open conversations that are replying. */
  running?: ReadonlySet<string>;
  /** Switching is unavailable, as while context is being changed. */
  disabled: boolean;
  onSelect: (id: string) => void;
  onClose: (id: string) => void;
  onMove: (id: string, index: number) => void;
  /** The conversation's own actions, listed after the tab's. */
  conversationItems?: (id: string) => ReactNode;
}) {
  const strip = useRef<HTMLDivElement>(null);
  const ids = tabs.map((tab) => tab.id);
  const list = useTabList(ids, active ?? "", onSelect, "manual");
  const desk = useDeskDock();
  const reorder = useTabReorder(
    strip,
    ids,
    onMove,
    desk
      ? {
          move: (_, x, y) => desk.move(x, y),
          end: (_, drop) => desk.end(drop),
        }
      : undefined,
    (id) => tabs.find((tab) => tab.id === id)?.title ?? id,
  );
  const menu = useContextMenu<string>();
  const close = useRef(onClose);
  close.current = onClose;
  // Closing the open conversation's tab opens a neighbour, which may be
  // closing too. So the kept tab opens first and the rest close after.
  const closing = useRef<{ keep: string; ids: string[] } | null>(null);
  const closeMany = (keep: string, ids: string[]) => {
    if (active !== null && ids.includes(active)) {
      closing.current = { keep, ids };
      onSelect(keep);
    } else ids.forEach((id) => onClose(id));
  };
  useEffect(() => {
    const pending = closing.current;
    closing.current = null;
    if (pending && pending.keep === active)
      pending.ids.forEach((id) => close.current(id));
  }, [active]);
  const menuItems = (id: string) => {
    const position = ids.indexOf(id);
    const others = ids.filter((other) => other !== id);
    const right = ids.slice(position + 1);
    return (
      <MenuGroups
        groups={[
          [
            <MenuItem
              shortcut="Del"
              disabled={disabled}
              onSelect={() => onClose(id)}
            >
              Close
            </MenuItem>,
            others.length > 0 && (
              <MenuItem
                disabled={disabled}
                onSelect={() => closeMany(id, others)}
              >
                Close others
              </MenuItem>
            ),
            right.length > 0 && (
              <MenuItem
                disabled={disabled}
                onSelect={() => closeMany(id, right)}
              >
                Close tabs to the right
              </MenuItem>
            ),
          ],
          [
            position > 0 && (
              <MenuItem
                shortcut={isMac ? "⇧⌘PgUp" : "Ctrl+Shift+PgUp"}
                onSelect={() => onMove(id, position - 1)}
              >
                Move tab left
              </MenuItem>
            ),
            position < ids.length - 1 && (
              <MenuItem
                shortcut={isMac ? "⇧⌘PgDn" : "Ctrl+Shift+PgDn"}
                onSelect={() => onMove(id, position + 1)}
              >
                Move tab right
              </MenuItem>
            ),
          ],
        ]}
      />
    );
  };
  return (
    <div
      ref={strip}
      className="file-tabs workspace-conversation-tabs"
      data-single={tabs.length === 1 || undefined}
      role="tablist"
      aria-label="Open conversations"
    >
      {tabs.map((tab, position) => {
        const props = list.tabProps(tab.id);
        const selected = tab.id === active;
        return (
          <div
            key={tab.id}
            className="file-tab"
            role="presentation"
            data-active={selected}
          >
            <button
              {...props}
              // The conversation below is the panel for whichever tab is
              // selected; it is not a separate element per tab.
              aria-controls={undefined}
              disabled={disabled && !selected}
              className="file-tab-name"
              // The full title, for a name the tab cuts short.
              title={tab.title}
              aria-keyshortcuts="Control+Shift+PageUp Control+Shift+PageDown Delete"
              onPointerDown={(event) => reorder.onPointerDown(tab.id, event)}
              onContextMenu={menu.onContextMenu(tab.id)}
              onKeyDown={(event) => {
                if (menu.onMenuKey(tab.id, event)) return;
                const step =
                  (event.ctrlKey || event.metaKey) && event.shiftKey
                    ? { PageUp: -1, PageDown: 1 }[event.key]
                    : undefined;
                if (event.key === "Delete") {
                  event.preventDefault();
                  if (!disabled) onClose(tab.id);
                } else if (step) {
                  event.preventDefault();
                  onMove(tab.id, position + step);
                  requestAnimationFrame(() => list.focus(tab.id));
                } else props.onKeyDown(event);
              }}
            >
              {(selected ? working : running?.has(tab.id)) && (
                <WorkStatus size="tab" state="running" label="" />
              )}
              <span className="file-tab-label">{tab.title}</span>
              {(selected ? working : running?.has(tab.id)) && (
                <span className="sr-only">, responding</span>
              )}
            </button>
            <button
              type="button"
              className="file-tab-close"
              data-close-tab={selected ? "conversation" : undefined}
              tabIndex={selected ? 0 : -1}
              aria-label={`Close ${tab.title}`}
              disabled={disabled}
              onClick={() => onClose(tab.id)}
            >
              <Icon size="sm" name="close" />
            </button>
          </div>
        );
      })}
      <ContextMenu
        menu={menu}
        label={`Actions for ${tabs.find((tab) => tab.id === menu.target)?.title ?? "tab"}`}
      >
        {menu.target !== undefined && ids.includes(menu.target) && (
          <>
            {menuItems(menu.target)}
            {conversationItems && (
              <>
                <MenuSeparator />
                {conversationItems(menu.target)}
              </>
            )}
          </>
        )}
      </ContextMenu>
    </div>
  );
}
