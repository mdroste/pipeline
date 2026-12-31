// The list beside a reader, and the one way it closes and opens again. Beside
// the text a closed list leaves a rail. In a narrow pane the list folds away
// under its own name, above the text. The report, both Deslopify views and the
// Pangram Check share it. Sources draws its own list and closes to the same
// rail.
import { useId, useRef, type ReactNode, type Ref } from "react";
import usePersistentPanelWidth from "../../hooks/usePersistentPanelWidth";
import IconButton from "../../ui/IconButton";
import Tooltip from "../../ui/Tooltip";
import { Icon } from "../../ui/icons";
import ResizeHandle from "../ResizeHandle";

/** The rail a closed list leaves at the edge of its pane. */
export function ClosedList({
  label = "Show contents",
  controls,
  onOpen,
  ref,
}: {
  label?: string;
  /** The id of the list it opens, when that is still in the page. */
  controls?: string;
  onOpen: () => void;
  ref?: Ref<HTMLButtonElement>;
}) {
  return (
    <Tooltip label={label} side="right">
      <button
        ref={ref}
        type="button"
        onClick={onOpen}
        aria-label={label}
        aria-expanded={false}
        aria-controls={controls}
        className="flex w-10 shrink-0 items-start justify-center border-r border-line pt-5 text-ink-muted hover:bg-sunken hover:text-ink focus-visible:-outline-offset-2"
      >
        <Icon size="md" name="sidebar" />
      </button>
    </Tooltip>
  );
}

export default function ContentsPane({
  compact,
  open,
  setOpen,
  summary,
  children,
}: {
  /** The pane is too narrow for a list beside the text. */
  compact: boolean;
  open: boolean;
  setOpen: (open: boolean) => void;
  /** A short count beside the heading. */
  summary?: string;
  children: ReactNode;
}) {
  const id = useId();
  const rail = useRef<HTMLButtonElement>(null);
  const [width, setWidth] = usePersistentPanelWidth(
    "pipeline.ui.reportContentsWidth",
    240,
    184,
    360,
  );
  const count = summary && (
    <span className="ml-auto text-ui-meta tabular-nums text-ink-muted">
      {summary}
    </span>
  );
  return (
    <>
      {compact && (
        <button
          type="button"
          aria-expanded={open}
          aria-controls={id}
          onClick={() => setOpen(!open)}
          className="reader-contents-toggle items-center gap-2"
        >
          Contents {count}
          <Icon size="sm" name={open ? "chevron-down" : "chevron-right"} />
        </button>
      )}
      {open ? (
        <nav
          id={id}
          aria-label="Table of contents"
          className={`toc-nav relative ${compact ? "toc-compact" : ""}`}
          style={{ width: compact ? "100%" : width }}
        >
          {!compact && (
            <div className="mb-4 flex items-center justify-between gap-2">
              <h4 className="text-ui-label font-semibold text-ink">Contents</h4>
              {count}
              <IconButton
                size="sm"
                label="Hide contents"
                onClick={() => {
                  setOpen(false);
                  requestAnimationFrame(() => rail.current?.focus());
                }}
              >
                <Icon name="chevron-left" />
              </IconButton>
            </div>
          )}
          {children}
          {!compact && (
            <ResizeHandle
              minRemaining={420}
              currentWidth={width}
              defaultWidth={240}
              label="Resize contents"
              min={184}
              max={360}
              onResize={setWidth}
            />
          )}
        </nav>
      ) : (
        <nav id={id} aria-label="Table of contents" hidden />
      )}
      {!compact && !open && (
        <ClosedList ref={rail} controls={id} onOpen={() => setOpen(true)} />
      )}
    </>
  );
}
