import ViewMenu from "../ViewMenu";
import { MenuItem, MenuLabel, MenuSeparator } from "../../ui/Menu";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";
import {
  createContext,
  useContext,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import useContainerWidth from "../../hooks/useContainerWidth";
import { followPointerDrag } from "../../lib/pointerDrag";
import {
  readOptionalPreference,
  writeOptionalPreference,
} from "../../lib/optionalPreference";
import "./console.css";

export type ConsolePosition = "left" | "right" | "bottom";
const KEY = "pipeline.review.console.position";
const positions: ConsolePosition[] = ["left", "right", "bottom"];
const Context = createContext<{
  position: ConsolePosition;
  preferred: ConsolePosition;
  compact: boolean;
  resetGeneration: number;
  reset: () => void;
  setPosition: (position: ConsolePosition) => void;
  setOpen: (open: boolean) => void;
  drag: (event: React.PointerEvent<HTMLElement>) => void;
} | null>(null);
export const useConsoleDock = () => useContext(Context);

/** CSS order moves the same mounted console and document, preserving readers. */
export default function ConsoleWorkspace({
  children,
  console: panel,
}: {
  children: ReactNode;
  console: ReactNode;
}) {
  const [ref, width] = useContainerWidth<HTMLDivElement>();
  const [preferred, setPreferred] = useState<ConsolePosition>(() => {
    const saved = readOptionalPreference(KEY);
    return positions.includes(saved as ConsolePosition)
      ? (saved as ConsolePosition)
      : "bottom";
  });
  const [open, setOpen] = useState(true);
  const [resetGeneration, setResetGeneration] = useState(0);
  const [preview, setPreview] = useState<ConsolePosition | null>(null);
  const cancel = useRef<(() => void) | null>(null);
  useEffect(() => () => cancel.current?.(), []);
  const compact = width !== null && width < 760;
  const position = compact || !open ? "bottom" : preferred;
  const setPosition = (next: ConsolePosition) => {
    setPreferred(next);
    writeOptionalPreference(KEY, next);
  };
  const reset = () => {
    cancel.current?.();
    setPosition("bottom");
    writeOptionalPreference("pipeline.review.console.width", "440");
    writeOptionalPreference("pipeline.review.console.height", "240");
    setResetGeneration((value) => value + 1);
  };
  const drag = (event: React.PointerEvent<HTMLElement>) => {
    if (event.button !== 0 || !event.isPrimary) return;
    cancel.current?.();
    let target: ConsolePosition | null = null;
    const locate = (x: number, y: number): ConsolePosition | null => {
      const box = ref.current?.getBoundingClientRect();
      if (
        !box ||
        x < box.left ||
        x > box.right ||
        y < box.top ||
        y > box.bottom
      )
        return null;
      if (compact || y > box.bottom - Math.min(120, box.height * 0.25))
        return "bottom";
      if (x < box.left + box.width * 0.3) return "left";
      if (x > box.right - box.width * 0.3) return "right";
      return null;
    };
    cancel.current = followPointerDrag(event, {
      move: (move) => {
        target = locate(move.clientX, move.clientY);
        setPreview(target);
      },
      end: (drop, release) => {
        if (release) target = locate(release.clientX, release.clientY);
        if (drop && target) {
          setPosition(target);
        }
        setPreview(null);
      },
    });
  };
  return (
    <Context.Provider
      value={{
        position,
        preferred,
        compact,
        setPosition,
        setOpen,
        drag,
        reset,
        resetGeneration,
      }}
    >
      <div
        ref={ref}
        className="review-console-workspace"
        data-position={panel ? position : "bottom"}
      >
        {children}
        {panel}
        {preview && (
          <div
            className="console-drop-preview"
            data-position={preview}
            role="status"
          >
            Dock the activity log{" "}
            {preview === "bottom" ? "below" : `on the ${preview}`}
          </div>
        )}
      </div>
    </Context.Provider>
  );
}

const POSITION_SCOPE = "Review output · all reviews";

/** The grip and the View menu in the activity log's header. Its children are
 * menu items for the log itself, shown above where the log sits; without a
 * page to dock in, they are all the menu has. */
export function ConsoleDockControls({ children }: { children?: ReactNode }) {
  const dock = useConsoleDock();
  if (!dock && !children) return null;
  return (
    <>
      {dock && (
        <IconButton
          label="Drag the activity log to dock it"
          tooltip="Drag to an edge, or use View to choose where the activity log sits."
          size="sm"
          className="console-drag-handle"
          onPointerDown={dock.drag}
        >
          <Icon name="grip" />
        </IconButton>
      )}
      <ViewMenu
        scope={children ? "Activity log" : POSITION_SCOPE}
        onReset={dock?.reset}
      >
        {children}
        {children && dock && (
          <>
            <MenuSeparator />
            <MenuLabel>{POSITION_SCOPE}</MenuLabel>
          </>
        )}
        {dock && (
          <div role="group" aria-label="Activity log position">
            {positions.map((position) => (
              <MenuItem
                key={position}
                checked={dock.preferred === position}
                onSelect={() => dock.setPosition(position)}
              >
                {position === "bottom"
                  ? "Bottom"
                  : position === "left"
                    ? "Left"
                    : "Right"}
              </MenuItem>
            ))}
          </div>
        )}
        {dock?.compact && dock.preferred !== "bottom" && (
          <MenuLabel>Below to fit this window</MenuLabel>
        )}
      </ViewMenu>
    </>
  );
}
