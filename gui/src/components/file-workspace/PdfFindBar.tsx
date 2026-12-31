// The PDF reader's find bar. The reader keeps what is typed, because its
// toolbar and keys open, close and repeat the same search, and pdf.js
// searches only when asked.
import { useState, type RefObject } from "react";
import FindBar from "../../ui/FindBar";

export interface PdfMatches {
  current: number;
  total: number;
  /** The whole PDF was searched and has none. */
  missing?: boolean;
}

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
  matches: PdfMatches;
  /** A document is loaded. */
  ready: boolean;
  inputRef: RefObject<HTMLInputElement | null>;
  /** Goes to the next match, or to the previous one. */
  onSearch: (previous: boolean) => void;
  onClose: () => void;
}) {
  // The count belongs to the last search, not to what is typed since.
  const [searched, setSearched] = useState("");
  const search = (previous: boolean) => {
    if (!query.trim() || !ready) return;
    setSearched(query);
    onSearch(previous);
  };
  const counted = Boolean(query) && searched === query;
  return (
    <FindBar
      label="Find in PDF"
      query={query}
      onQuery={onQueryChange}
      found={counted ? matches : null}
      busy={counted && !matches.total && !matches.missing}
      ready={ready}
      inputRef={inputRef}
      onFind={() => search(false)}
      onNext={() => search(false)}
      onPrevious={() => search(true)}
      onClose={onClose}
    />
  );
}
