import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import ResizeHandle from "./ResizeHandle";
import { MenuGroups, MenuItem, MenuLabel } from "../ui/Menu";
import { ContextMenu, useContextMenu } from "../ui/ContextMenu";
import "./SplitView.css";

type Direction = "auto" | "horizontal" | "vertical";
const ARRANGEMENTS: { value: Direction; label: string }[] = [
  { value: "auto", label: "Automatic" },
  { value: "horizontal", label: "Side by side" },
  { value: "vertical", label: "Stacked" },
];
function restore(key: string) {
  try {
    const saved = JSON.parse(localStorage.getItem(key) ?? "null");
    return {
      ratio: Number.isFinite(saved?.ratio)
        ? Math.max(0, Math.min(1, saved.ratio))
        : 0.5,
      direction: (["auto", "horizontal", "vertical"].includes(saved?.direction)
        ? saved.direction
        : "auto") as Direction,
    };
  } catch {
    return { ratio: 0.5, direction: "auto" as Direction };
  }
}

/**
 * Two persistent panes with local fit constraints and a shared splitter.
 * Without the toolbar the arrangement is fixed by `direction` and both panes
 * always show, sharing whatever room there is.
 */
export default function SplitView({
  first,
  second,
  firstLabel,
  secondLabel,
  storageKey,
  direction: fixedDirection,
  toolbar = true,
  className,
}: {
  first: ReactNode;
  second: ReactNode;
  firstLabel: string;
  secondLabel: string;
  storageKey: string;
  direction?: "horizontal" | "vertical";
  toolbar?: boolean;
  className?: string;
}) {
  const [preference, setPreference] = useState(() => restore(storageKey));
  const [focus, setFocus] = useState<"first" | "second" | "both">("both");
  const [lastPane, setLastPane] = useState<"first" | "second">("first");
  const [size, setSize] = useState({ width: 0, height: 0 });
  const root = useRef<HTMLDivElement>(null);
  const id = useId();
  const menu = useContextMenu<"toolbar">();
  useLayoutEffect(() => {
    const element = root.current;
    if (!element) return;
    const measure = () => {
      const r = element.getBoundingClientRect();
      const css = getComputedStyle(element);
      if (r.width > 0 && r.height > 0)
        setSize({
          width:
            r.width -
            (parseFloat(css.paddingLeft) || 0) -
            (parseFloat(css.paddingRight) || 0),
          height:
            r.height -
            (parseFloat(css.paddingTop) || 0) -
            (parseFloat(css.paddingBottom) || 0),
        });
    };
    measure();
    const observer =
      typeof ResizeObserver === "undefined"
        ? null
        : new ResizeObserver(measure);
    observer?.observe(element);
    return () => observer?.disconnect();
  }, []);
  const direction = fixedDirection
    ? fixedDirection
    : preference.direction === "auto"
      ? size.width >= 960
        ? "horizontal"
        : "vertical"
      : preference.direction;
  const vertical = direction === "vertical";
  const available = Math.max(0, (vertical ? size.height : size.width) - 12);
  const minimum = toolbar
    ? vertical
      ? 240
      : 320
    : Math.min(vertical ? 160 : 240, available / 2);
  const fits = available >= minimum * 2;
  const shown = !toolbar
    ? "both"
    : focus === "both" && !fits
      ? lastPane
      : focus;
  const firstSize = Math.max(
    minimum,
    Math.min(available - minimum, available * preference.ratio),
  );
  const update = (next: typeof preference) => {
    setPreference(next);
    try {
      localStorage.setItem(storageKey, JSON.stringify(next));
    } catch {
      /* Layout remains usable without storage. */
    }
  };
  return (
    <div className={className ? `split-view ${className}` : "split-view"}>
      <div
        hidden={!toolbar}
        className="split-view-toolbar"
        role="group"
        aria-label={`${firstLabel} and ${secondLabel} layout`}
        onContextMenu={menu.onContextMenu("toolbar")}
      >
        <label>
          Layout{" "}
          <select
            aria-label="Pane arrangement"
            value={preference.direction}
            onChange={(e) =>
              update({ ...preference, direction: e.target.value as Direction })
            }
          >
            {ARRANGEMENTS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </label>
        <button
          type="button"
          aria-controls={`${id}-first`}
          aria-pressed={shown === "first"}
          title={firstLabel}
          onClick={() => setFocus("first")}
        >
          First pane
        </button>
        <button
          type="button"
          aria-controls={`${id}-second`}
          aria-pressed={shown === "second"}
          title={secondLabel}
          onClick={() => setFocus("second")}
        >
          Second pane
        </button>
        {fits && (
          <button
            type="button"
            aria-pressed={shown === "both"}
            onClick={() => setFocus("both")}
          >
            Both panes
          </button>
        )}
      </div>
      <ContextMenu
        menu={menu}
        label={`${firstLabel} and ${secondLabel} layout`}
      >
        <MenuGroups
          groups={[
            [
              <MenuLabel>Layout</MenuLabel>,
              ...ARRANGEMENTS.map((option) => (
                <MenuItem
                  checked={preference.direction === option.value}
                  onSelect={() =>
                    update({ ...preference, direction: option.value })
                  }
                >
                  {option.label}
                </MenuItem>
              )),
            ],
            [
              <MenuLabel>Show</MenuLabel>,
              <MenuItem
                checked={shown === "first"}
                onSelect={() => setFocus("first")}
              >
                {firstLabel}
              </MenuItem>,
              <MenuItem
                checked={shown === "second"}
                onSelect={() => setFocus("second")}
              >
                {secondLabel}
              </MenuItem>,
              fits && (
                <MenuItem
                  checked={shown === "both"}
                  onSelect={() => setFocus("both")}
                >
                  Both panes
                </MenuItem>
              ),
            ],
          ]}
        />
      </ContextMenu>
      <div ref={root} className={`split-view-body split-view-${direction}`}>
        <section
          id={`${id}-first`}
          aria-label={firstLabel}
          hidden={shown === "second"}
          onFocusCapture={() => setLastPane("first")}
          className="split-view-pane"
          style={
            shown === "both"
              ? { flex: "0 0 auto", [vertical ? "height" : "width"]: firstSize }
              : { flex: 1 }
          }
        >
          <div className="split-view-content">{first}</div>
          {shown === "both" && (
            <ResizeHandle
              label={`Resize ${firstLabel}`}
              controlsId={`${id}-first`}
              edge={vertical ? "bottom" : "right"}
              currentWidth={firstSize}
              defaultWidth={available / 2}
              min={minimum}
              max={available - minimum}
              minRemaining={0}
              onResize={(value) =>
                update({ ...preference, ratio: value / available })
              }
            />
          )}
        </section>
        <section
          id={`${id}-second`}
          aria-label={secondLabel}
          hidden={shown === "first"}
          onFocusCapture={() => setLastPane("second")}
          className="split-view-pane split-view-second"
        >
          <div className="split-view-content">{second}</div>
        </section>
      </div>
    </div>
  );
}
