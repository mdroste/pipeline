import { createContext, useContext, useState, type Dispatch } from "react";
import { createPortal } from "react-dom";
import useModalDialog from "../../hooks/useModalDialog";
import type {
  NotificationAction,
  NotificationState,
  SavedNotification,
} from "../../lib/notificationState";
import { persistentNotification } from "../../lib/notificationState";
import "../WorkspaceNavigation.css";
import PaneHeader from "../../ui/PaneHeader";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";

export const NotificationContext = createContext<{
  state: NotificationState;
  dispatch: Dispatch<NotificationAction>;
} | null>(null);
export function NotificationHistoryButton() {
  const context = useContext(NotificationContext);
  const [open, setOpen] = useState(false);
  if (!context) return null;
  const count = context.state.items.filter(
    (item) => item.active && persistentNotification(item),
  ).length;
  return (
    <>
      <button
        type="button"
        className="ui-button ui-button--quiet ui-button--sm !min-h-7 !py-0"
        onClick={() => {
          context.state.visible.forEach((id) =>
            context.dispatch({ type: "hide", id }),
          );
          setOpen(true);
        }}
        aria-haspopup="dialog"
      >
        Notifications{count > 0 ? ` (${count})` : ""}
      </button>
      {open && <NotificationHistory onClose={() => setOpen(false)} />}
    </>
  );
}
function NotificationHistory({ onClose }: { onClose: () => void }) {
  const { state, dispatch } = useContext(NotificationContext)!;
  const ref = useModalDialog<HTMLDivElement>(onClose, true, true);
  const act = (item: SavedNotification) => {
    dispatch({ type: "dismiss", id: item.id });
    onClose();
    item.action?.run();
  };
  return createPortal(
    <div
      className="workspace-picker-backdrop"
      onPointerDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        ref={ref}
        role="dialog"
        aria-modal="true"
        aria-label="Notifications"
        tabIndex={-1}
        className="ui-overlay-frame w-full max-w-xl max-h-[80dvh] overflow-auto"
      >
        <PaneHeader
          title="Notifications"
          actions={
            <IconButton label="Close notifications" onClick={onClose}>
              <Icon name="close" />
            </IconButton>
          }
        />
        <div className="p-4 space-y-3">
          {!state.items.length && (
            <p className="text-ui-label text-ink-muted">
              No notifications yet.
            </p>
          )}
          {state.items.map((item) => (
            <article
              key={item.id}
              className="rounded-ui-sm border border-line p-3 text-ui-label"
            >
              <p className="whitespace-pre-wrap break-words select-text">
                {item.message}
              </p>
              <div className="mt-2 flex flex-wrap items-center gap-2">
                <span className="text-ui-meta text-ink-muted">
                  {item.kind === "error"
                    ? "Error"
                    : item.kind === "success"
                      ? "Completed"
                      : "Information"}
                  {item.occurrences > 1
                    ? ` · ${item.occurrences} occurrences`
                    : ""}
                </span>
                {item.action && (
                  <button
                    className="ui-button ui-button--sm"
                    onClick={() => act(item)}
                  >
                    {item.action.label}
                  </button>
                )}
                {item.active && persistentNotification(item) && (
                  <button
                    className="ui-button ui-button--quiet ui-button--sm"
                    onClick={() => dispatch({ type: "dismiss", id: item.id })}
                  >
                    Dismiss
                  </button>
                )}
              </div>
            </article>
          ))}
        </div>
        {state.items.some(
          (item) => !item.active || !persistentNotification(item),
        ) && (
          <footer className="ui-overlay-footer">
            <button
              className="ui-button ui-button--quiet"
              onClick={() => dispatch({ type: "clear" })}
            >
              Clear dismissed and routine notifications
            </button>
          </footer>
        )}
      </div>
    </div>,
    document.body,
  );
}
