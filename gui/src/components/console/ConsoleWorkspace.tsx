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
const positions: ConsolePosition[] = ["left", "bottom", "right"];
const Context = createContext<{
  position: ConsolePosition;
  preferred: ConsolePosition;
  compact: boolean;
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
  const [preview, setPreview] = useState<ConsolePosition | null>(null);
  const cancel = useRef<(() => void) | null>(null);
  useEffect(() => () => cancel.current?.(), []);
  const compact = width !== null && width < 760;
  const position = compact || !open ? "bottom" : preferred;
  const setPosition = (next: ConsolePosition) => {
    setPreferred(next);
    writeOptionalPreference(KEY, next);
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
      value={{ position, preferred, compact, setPosition, setOpen, drag }}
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
            Dock console {preview === "bottom" ? "below" : `on the ${preview}`}
          </div>
        )}
      </div>
    </Context.Provider>
  );
}

export function ConsoleDockControls() {
  const dock = useConsoleDock();
  if (!dock) return null;
  return (
    <>
      <button
        type="button"
        className="console-drag-handle"
        aria-label="Drag console to dock"
        title="Drag to the left, right, or bottom. Use Console position to move with the keyboard."
        onPointerDown={dock.drag}
      >
        ⠿
      </button>
      <select
        className="console-position"
        aria-label="Console position"
        value={dock.preferred}
        onChange={(e) => dock.setPosition(e.target.value as ConsolePosition)}
        title={
          dock.compact
            ? "Docked below to fit this window; your side preference is remembered"
            : "Console position"
        }
      >
        <option value="bottom">Bottom</option>
        <option value="left">Left</option>
        <option value="right">Right</option>
      </select>
    </>
  );
}
