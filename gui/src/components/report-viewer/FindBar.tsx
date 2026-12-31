// The find bar over a report or a notebook: ui/FindBar floating over the text,
// with the search in useFindBar.
import type { ReactNode } from "react";
import type { useFindBar } from "../../hooks/useFindBar";
import SharedFindBar from "../../ui/FindBar";

export default function FindBar({
  find,
  label = "Find in report",
  children,
}: {
  find: ReturnType<typeof useFindBar>;
  label?: string;
  /** More about the matches, on a line of its own. */
  children?: ReactNode;
}) {
  if (!find.open) return null;
  return (
    <SharedFindBar
      floating
      label={label}
      query={find.query}
      onQuery={find.setQuery}
      found={{
        current: find.current + 1,
        total: find.count,
        more: find.capped,
      }}
      onNext={find.next}
      onPrevious={find.prev}
      onClose={find.close}
    >
      {children}
    </SharedFindBar>
  );
}
