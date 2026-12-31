import { createContext, useLayoutEffect, useRef, type ReactNode } from "react";
import useContainerWidth from "../../hooks/useContainerWidth";
import usePersistentPanelWidth from "../../hooks/usePersistentPanelWidth";
import PaneHeader from "../../ui/PaneHeader";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";
import ResizeHandle from "../ResizeHandle";
import "../WorkspaceInspector.css";

export const WideInspectorContext = createContext(false);
/** Retain the transcript and inspector DOM across responsive layout changes. */
export default function ConversationReadingArea({
  children,
  inspector,
  open,
  title,
  onClose,
}: {
  children: ReactNode;
  inspector?: ReactNode;
  open: boolean;
  title: string;
  onClose?: () => void;
}) {
  const [container, available] = useContainerWidth<HTMLDivElement>();
  const [width, setWidth] = usePersistentPanelWidth(
    "pipeline.workspace.inspectorWidth",
    360,
    280,
    640,
  );
  const pane = useRef<HTMLElement>(null);
  const closeLabel = `Close ${title.charAt(0).toLowerCase()}${title.slice(1)}`;
  const scale =
    Number.parseFloat(getComputedStyle(document.documentElement).fontSize) /
      16 || 1;
  const wide = (available ?? 0) >= 800 * scale;
  useLayoutEffect(() => {
    if (!open || !pane.current) return;
    const trigger = document.activeElement;
    const element = pane.current;
    if (!element.contains(document.activeElement))
      element.focus({ preventScroll: true });
    return () => {
      if (
        trigger instanceof HTMLElement &&
        trigger.isConnected &&
        (element.contains(document.activeElement) ||
          document.activeElement === document.body)
      )
        trigger.focus({ preventScroll: true });
    };
  }, [open]);
  return (
    <WideInspectorContext.Provider value={wide}>
      <div
        ref={container}
        className="conversation-reading-area"
        data-wide={wide}
      >
        <div className="conversation-transcript-slot" hidden={open && !wide}>
          {children}
        </div>
        <aside
          ref={pane}
          hidden={!open}
          className="conversation-inspector-slot"
          aria-label={title}
          tabIndex={-1}
          style={{
            width: wide
              ? Math.min(width, (available ?? 800) - 360 * scale)
              : undefined,
          }}
          onKeyDown={(event) => {
            // A dialog opened from the pane is outside it, and takes its own
            // Escape.
            if (
              event.key === "Escape" &&
              !event.defaultPrevented &&
              event.currentTarget.contains(event.target as Node)
            ) {
              event.preventDefault();
              event.stopPropagation();
              onClose?.();
            }
          }}
        >
          {open && wide && (
            <ResizeHandle
              label="Resize inspector"
              edge="left"
              min={280}
              max={640}
              minRemaining={360 * scale}
              currentWidth={width}
              defaultWidth={360}
              onResize={setWidth}
            />
          )}
          <PaneHeader
            title={title}
            actions={
              <IconButton label={closeLabel} onClick={onClose}>
                <Icon name="close" />
              </IconButton>
            }
          />
          <div className="workspace-assistant-inspector">{inspector}</div>
        </aside>
      </div>
    </WideInspectorContext.Provider>
  );
}
