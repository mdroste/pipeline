// The PDF reader's search bar. The reader keeps what is typed, because its
// toolbar and keys open, close and repeat the same search.
import type { RefObject } from "react";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";

export default function PdfFindBar({
  query,
  onQueryChange,
  matches,
  ready,
  inputRef,
  onSearch,
  onClose,
}: {
  query: string;
  onQueryChange: (query: string) => void;
  matches: { current: number; total: number };
  /** A document is loaded. */
  ready: boolean;
  inputRef: RefObject<HTMLInputElement | null>;
  /** Goes to the next match, or to the previous one. */
  onSearch: (previous: boolean) => void;
  onClose: () => void;
}) {
  return (
    <form
      className="pdf-findbar"
      aria-label="Search PDF"
      onKeyDown={(event) => {
        if (event.key === "Escape") {
          event.preventDefault();
          event.stopPropagation();
          onClose();
        } else if (event.key === "Enter" && event.shiftKey) {
          event.preventDefault();
          onSearch(true);
        }
      }}
      onSubmit={(e) => {
        e.preventDefault();
        if (query.trim() && ready) onSearch(false);
      }}
    >
      <Icon name="search" className="h-4 w-4 shrink-0" />
      <input
        ref={inputRef}
        aria-label="Find in PDF"
        value={query}
        placeholder="Find text in PDF"
        onChange={(e) => onQueryChange(e.target.value)}
      />
      <button className="pdf-find-submit" disabled={!query.trim() || !ready}>
        Find
      </button>
      <span
        className="pdf-find-count"
        role="status"
        aria-label="Search matches"
      >
        {query ? `${matches.current} / ${matches.total}` : ""}
      </span>
      <IconButton
        label="Previous match"
        tooltip="Previous match (Shift+Enter)"
        disabled={!query.trim() || !ready}
        onClick={() => onSearch(true)}
      >
        <Icon name="chevron-left" />
      </IconButton>
      <IconButton
        label="Next match"
        tooltip="Next match (Enter)"
        disabled={!query.trim() || !ready}
        onClick={() => onSearch(false)}
      >
        <Icon name="chevron-right" />
      </IconButton>
      <IconButton
        label="Close search"
        tooltip="Close search (Esc)"
        onClick={onClose}
      >
        <Icon name="close" />
      </IconButton>
    </form>
  );
}
