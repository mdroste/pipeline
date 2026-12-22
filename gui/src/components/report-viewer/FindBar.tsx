// The find bar over a report, shared by the Markdown reader and the edits
// reader. The search itself lives in useFindBar; this only draws it.
import type { ReactNode } from "react";
import type { useFindBar } from "../../hooks/useFindBar";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";

export default function FindBar({
  find,
  children,
}: {
  find: ReturnType<typeof useFindBar>;
  /** More about the matches, on a line of its own. */
  children?: ReactNode;
}) {
  if (!find.open) return null;
  return (
    <div className="ui-overlay-frame absolute right-3 top-2 z-20 flex max-w-[calc(100%-1.5rem)] flex-wrap items-center gap-1 p-2">
      <input
        autoFocus
        aria-label="Find in report"
        value={find.query}
        onChange={(e) => find.setQuery(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            e.shiftKey ? find.prev() : find.next();
          }
          if (e.key === "Escape") find.close();
        }}
        placeholder="Find in report…"
        className="w-44 bg-transparent px-1.5 py-0.5 text-ui-body text-ink"
      />
      <span className="min-w-12 text-right text-ui-meta tabular-nums text-ink-muted">
        {find.count > 0
          ? `${find.current + 1}/${find.count}${find.capped ? "+" : ""}`
          : "0/0"}
      </span>
      <IconButton
        label="Previous match"
        tooltip="Previous match (Shift+Enter)"
        size="sm"
        onClick={find.prev}
        disabled={find.count === 0}
      >
        <Icon name="arrow-up" className="h-4 w-4" />
      </IconButton>
      <IconButton
        label="Next match"
        tooltip="Next match (Enter)"
        size="sm"
        onClick={find.next}
        disabled={find.count === 0}
      >
        <Icon name="arrow-down" className="h-4 w-4" />
      </IconButton>
      <IconButton
        label="Close find"
        size="sm"
        onClick={find.close}
        tooltip="Close (Esc)"
      >
        <Icon name="close" className="h-4 w-4" />
      </IconButton>
      {children}
    </div>
  );
}
