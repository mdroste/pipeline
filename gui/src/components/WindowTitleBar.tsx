import { useEffect, useState } from "react";
import { appClient } from "../lib/appClient";
import IconButton from "../ui/IconButton";
import { Icon } from "../ui/icons";
import { withShortcut } from "./app/shortcuts";

/**
 * A stable title strip above both the sidebar and page content: the sidebar
 * toggle, then where the window is ("Thesis draft › Files"). On Windows, whose
 * window has no native title, the app's name leads the location. The strip
 * drags the window; its text is not a control. Back and Forward are keyboard,
 * mouse and menu commands (app/historyNavigation), not buttons here.
 */
export default function WindowTitleBar({
  isMac,
  isWindows = false,
  collapsed,
  onToggleSidebar,
  actionsRef,
  location = [],
}: {
  isMac: boolean;
  isWindows?: boolean;
  collapsed: boolean;
  onToggleSidebar: () => void;
  /** Single-view pages can dock their layout controls beside the location. */
  actionsRef?: (element: HTMLDivElement | null) => void;
  /** From the outermost place to the current page. */
  location?: readonly string[];
}) {
  // AppKit's centerline varies between builds and is independent of text scale.
  const [center, setCenter] = useState(16);
  useEffect(() => {
    if (!isMac) return;
    void appClient
      .trafficLightCenter()
      .then((value) => {
        if (value != null) setCenter(value);
      })
      .catch(() => {});
  }, [isMac]);

  const vertical = isMac
    ? "z-ui-pane-overlay !h-[24px] !w-[24px] -translate-y-1/2"
    : "top-0.5 z-ui-sticky !h-6 !w-6";
  const focus =
    "focus-visible:!outline-1 focus-visible:!-outline-offset-1 focus-visible:!outline-ink-muted";
  const label = collapsed ? "Expand sidebar" : "Collapse sidebar";
  return (
    <div
      data-testid="window-title-bar"
      data-tauri-drag-region={isMac || isWindows ? "deep" : undefined}
      className="relative h-8 shrink-0 select-none border-b border-line bg-sunken"
      style={isMac ? { height: center * 2 } : undefined}
    >
      <IconButton
        label={label}
        tooltip={withShortcut(label, "toggleSidebar")}
        aria-expanded={!collapsed}
        tooltipSide="right"
        size="sm"
        style={isMac ? { top: center } : undefined}
        className={`absolute ${isMac ? "left-[76px]" : "left-3"} ${vertical} ${focus}`}
        onClick={onToggleSidebar}
      >
        <Icon name="sidebar" />
      </IconButton>
      <div
        className={`absolute inset-y-0 flex min-w-0 items-center gap-3 ${
          isMac ? "left-[108px]" : "left-11"
        } ${isWindows ? "right-[150px]" : "right-4"}`}
      >
        {(location.length > 0 || isWindows) && (
          <p
            data-testid="window-location"
            className="pointer-events-none flex min-w-0 flex-1 items-center gap-1 text-ui-label text-ink-muted"
          >
            {isWindows && (
              <span className="mr-2 shrink-0 font-semibold text-ink">
                Pipeline
              </span>
            )}
            {location.length > 0 && <span className="sr-only">Location: </span>}
            {location.map((place, index) => {
              const last = index === location.length - 1;
              return (
                <span
                  key={`${index}:${place}`}
                  className={`flex min-w-0 items-center gap-1 ${last ? "shrink" : "max-w-[40%] shrink-[2]"}`}
                >
                  {index > 0 && (
                    <>
                      <Icon
                        size="sm"
                        name="chevron-right"
                        className="shrink-0 opacity-70"
                      />
                      <span className="sr-only">, </span>
                    </>
                  )}
                  <span
                    className={`truncate ${last ? "font-medium text-ink" : ""}`}
                  >
                    {place}
                  </span>
                </span>
              );
            })}
          </p>
        )}
        {actionsRef && (
          <div
            ref={actionsRef}
            className="ml-auto min-w-0 max-w-[75%] empty:hidden"
          />
        )}
      </div>
    </div>
  );
}
