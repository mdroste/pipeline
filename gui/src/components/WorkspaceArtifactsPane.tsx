import PaneHeader from "../ui/PaneHeader";
// The docked frame is independent of the lazy file viewers it contains.
import {
  createContext,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import usePersistentPanelWidth from "../hooks/usePersistentPanelWidth";
import IconButton from "../ui/IconButton";
import { Icon } from "../ui/icons";
import ResizeHandle from "./ResizeHandle";

const DEFAULT_WIDTH = 520;
const MIN_WIDTH = 300;
const MAX_WIDTH = 1000;

/** Where the files inside put what belongs in the pane’s header. */
export const ArtifactsHeaderSlot = createContext<HTMLElement | null>(null);

export default function WorkspaceArtifactsPane({
  id,
  deskWidth,
  onCollapse,
  children,
}: {
  id: string;
  deskWidth: number | null;
  onCollapse: () => void;
  children: ReactNode;
}) {
  const pane = useRef<HTMLElement>(null);
  const [headerSlot, setHeaderSlot] = useState<HTMLElement | null>(null);
  const [width, setWidth] = usePersistentPanelWidth(
    "pipeline.workspace.artifactsWidth",
    DEFAULT_WIDTH,
    MIN_WIDTH,
    MAX_WIDTH,
  );
  useLayoutEffect(() => {
    const element = pane.current;
    if (!element) return;
    const trigger = document.activeElement;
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
  }, []);

  return (
    <section
      ref={pane}
      id={id}
      aria-label="Conversation files"
      tabIndex={-1}
      className="workspace-artifacts-pane"
      onKeyDown={(event) => {
        if (event.key !== "Escape" || event.defaultPrevented) return;
        event.preventDefault();
        event.stopPropagation();
        onCollapse();
      }}
    >
      <ResizeHandle
        label="Resize conversation files"
        edge="left"
        min={MIN_WIDTH}
        max={MAX_WIDTH}
        minRemaining={Math.min(320, (deskWidth ?? 640) / 2)}
        currentWidth={width}
        defaultWidth={DEFAULT_WIDTH}
        onResize={setWidth}
        controlsId={id}
      />
      <PaneHeader
        title="Conversation files"
        actions={
          <>
            <span ref={setHeaderSlot} className="contents" />
            <IconButton
              label="Close conversation files"
              size="sm"
              onClick={onCollapse}
            >
              <Icon name="close" />
            </IconButton>
          </>
        }
      />
      <ArtifactsHeaderSlot.Provider value={headerSlot}>
        <div className="min-h-0 flex-1 overflow-hidden">{children}</div>
      </ArtifactsHeaderSlot.Provider>
    </section>
  );
}
