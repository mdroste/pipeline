import type { ComponentPropsWithoutRef, ReactNode } from "react";
import PaneHeader from "../ui/PaneHeader";
import PageHeader from "../ui/PageHeader";
import ResizeHandle from "./ResizeHandle";

interface Props extends ComponentPropsWithoutRef<"aside"> {
  width: number;
  defaultWidth: number;
  min: number;
  max: number;
  onResize: (width: number) => void;
  resizeLabel: string;
  side?: "left" | "right";
  /** Fill an already allocated pane; do not measure or resize its contents. */
  fill?: boolean;
}

/** Shared shell: keep scroll containers inside so the divider stays reachable. */
export default function SidebarPanel({
  width,
  defaultWidth,
  min,
  max,
  onResize,
  resizeLabel,
  side = "left",
  children,
  className = "",
  style,
  fill = false,
  ...props
}: Props) {
  return (
    <aside
      {...props}
      style={{ ...style, width: fill ? undefined : width }}
      className={`relative flex min-h-0 min-w-0 shrink-0 flex-col border-line text-ink
                  ${fill ? "flex-1 overflow-hidden bg-surface" : `bg-surface ${side === "left" ? "border-r" : "border-l"}`} ${className}`}
    >
      {children}
      {!fill && (
        <ResizeHandle
          currentWidth={width}
          defaultWidth={defaultWidth}
          min={min}
          max={max}
          onResize={onResize}
          label={resizeLabel}
          edge={side === "left" ? "right" : "left"}
        />
      )}
    </aside>
  );
}

export function SidebarHeader({
  title,
  actions,
  children,
  heading = "h2",
}: {
  title: string;
  actions?: ReactNode;
  children?: ReactNode;
  heading?: "h1" | "h2";
}) {
  if (heading === "h1")
    return (
      <div className="shrink-0">
        <PageHeader
          title={title}
          variant="workspace"
          action={actions}
          context={children}
        />
      </div>
    );
  return (
    <PaneHeader title={title} actions={actions}>
      {children}
    </PaneHeader>
  );
}
