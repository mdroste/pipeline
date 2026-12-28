import { useId, type ReactNode } from "react";
import usePersistentPanelWidth from "../../hooks/usePersistentPanelWidth";
import ResizeHandle from "../ResizeHandle";
import { Button, EmptyState, IconButton } from "../../ui";
import { Icon } from "../../ui/icons";

export default function FileWorkspaceLayout({
  id,
  open,
  compact,
  browsing = false,
  onClose,
  browser,
  children,
}: {
  id: string;
  open: boolean;
  compact: boolean;
  browsing?: boolean;
  onClose: () => void;
  browser: ReactNode;
  children: ReactNode;
}) {
  const paneId = useId();
  const overlay = compact && !browsing;
  const visible = browsing || open;
  const [width, setWidth] = usePersistentPanelWidth(
    `pipeline.files.explorerWidth.${id}`,
    220,
    160,
    400,
  );
  return (
    <div
      className="file-workspace-body"
      data-browser={visible ? "open" : "closed"}
      data-compact={overlay}
      data-browsing={browsing || undefined}
    >
      {overlay && open && (
        <button
          className="file-explorer-scrim"
          aria-label="Close file list"
          onClick={onClose}
        />
      )}
      <div
        id={paneId}
        className="file-browser-slot"
        hidden={!visible}
        style={browsing ? undefined : { width }}
        onKeyDown={(event) => {
          if (overlay && event.key === "Escape" && !event.defaultPrevented) {
            event.preventDefault();
            event.stopPropagation();
            onClose();
          }
        }}
      >
        {overlay && (
          <div className="file-explorer-heading">
            <span>Files</span>
            <IconButton size="sm" label="Hide file list" onClick={onClose}>
              <Icon name="close" />
            </IconButton>
          </div>
        )}
        {browser}
        {!compact && (
          <ResizeHandle
            label="Resize file list"
            edge="right"
            currentWidth={width}
            defaultWidth={220}
            min={160}
            max={400}
            minRemaining={400}
            controlsId={paneId}
            onResize={setWidth}
          />
        )}
      </div>
      {children}
    </div>
  );
}

/** The editor with no file open, and where to find one. */
export function NoFileOpen({
  listShown,
  onShowList,
}: {
  /** Whether the file list is showing; undefined when there is none. */
  listShown?: boolean;
  onShowList: () => void;
}) {
  return (
    <div className="file-empty">
      <EmptyState
        icon={<Icon name="file" className="h-8 w-8" />}
        title="No file open."
        description={listShown ? "Choose a file from the list." : undefined}
        action={
          listShown === false && (
            <Button onClick={onShowList}>Show file list</Button>
          )
        }
      />
    </div>
  );
}
