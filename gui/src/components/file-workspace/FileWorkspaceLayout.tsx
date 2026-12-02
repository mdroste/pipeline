import { useId, type ReactNode } from "react";
import usePersistentPanelWidth from "../../hooks/usePersistentPanelWidth";
import ResizeHandle from "../ResizeHandle";
import { IconButton } from "../../ui";
import { Icon } from "../../ui/icons";

export default function FileWorkspaceLayout({
  id,
  open,
  compact,
  onClose,
  browser,
  children,
}: {
  id: string;
  open: boolean;
  compact: boolean;
  onClose: () => void;
  browser: ReactNode;
  children: ReactNode;
}) {
  const paneId = useId();
  const [width, setWidth] = usePersistentPanelWidth(
    `pipeline.files.explorerWidth.${id}`,
    220,
    160,
    400,
  );
  return (
    <div
      className="file-workspace-body"
      data-browser={open ? "open" : "closed"}
      data-compact={compact}
    >
      {compact && open && (
        <button
          className="file-explorer-scrim"
          aria-label="Close file list"
          onClick={onClose}
        />
      )}
      <div
        id={paneId}
        className="file-browser-slot"
        hidden={!open}
        style={{ width }}
        onKeyDown={(event) => {
          if (compact && event.key === "Escape" && !event.defaultPrevented) {
            event.preventDefault();
            event.stopPropagation();
            onClose();
          }
        }}
      >
        {compact && (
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
