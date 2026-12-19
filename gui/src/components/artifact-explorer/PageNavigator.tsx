import { Icon } from "../../ui/icons";
import Tooltip from "../../ui/Tooltip";
import { memo, useEffect, useMemo, useRef, useState } from "react";
import type { ArtifactEntry, PageArtifactIndex } from "../../lib/artifactTypes";
import {
  MAX_INDEXED_PAGES,
  pageNumber,
  pageSelection,
  selectedPage,
} from "./navigation";
export const PageBrowser = memo(function PageBrowser({
  items,
  index,
  onSelect,
  selected,
}: {
  items: ArtifactEntry[];
  index?: PageArtifactIndex | null;
  onSelect: (path: string) => void;
  selected: string;
}) {
  const sorted = useMemo(
    () => [...items].sort((a, b) => pageNumber(a) - pageNumber(b)),
    [items],
  );
  const indexedCount =
    index && Number.isSafeInteger(index.count)
      ? Math.min(Math.max(index.count, 0), MAX_INDEXED_PAGES)
      : 0;
  const legacyPages = useMemo(
    () =>
      sorted
        .map((item) => ({ number: pageNumber(item), item }))
        .filter(
          ({ number }) =>
            Number.isFinite(number) && number !== Number.MAX_SAFE_INTEGER,
        ),
    [sorted],
  );
  const selectedNumber = useMemo(() => {
    if (index) {
      const page = selectedPage(selected);
      return page !== null && page <= indexedCount ? page : null;
    }
    return (
      legacyPages.find(({ item }) => item.rel_path === selected)?.number ?? null
    );
  }, [index, indexedCount, legacyPages, selected]);
  const [draftPage, setDraftPage] = useState("");
  // Escape blurs the box; the blur must not commit the abandoned draft.
  const cancelDraft = useRef(false);

  useEffect(() => {
    setDraftPage(selectedNumber?.toString() ?? "");
  }, [selectedNumber]);

  const lastPage = index
    ? indexedCount
    : (legacyPages[legacyPages.length - 1]?.number ?? 0);
  const selectedLegacyIndex = index
    ? -1
    : legacyPages.findIndex(({ number }) => number === selectedNumber);
  const hasPrevious =
    selectedNumber !== null &&
    (index ? selectedNumber > 1 : selectedLegacyIndex > 0);
  const hasNext =
    lastPage > 0 &&
    (selectedNumber === null ||
      (index
        ? selectedNumber < indexedCount
        : selectedLegacyIndex < legacyPages.length - 1));

  const selectPage = (page: number) => {
    if (index) {
      if (Number.isInteger(page) && page >= 1 && page <= indexedCount) {
        onSelect(pageSelection(page));
        return true;
      }
      return false;
    }
    const match = legacyPages.find(({ number }) => number === page);
    if (!match) return false;
    onSelect(match.item.rel_path);
    return true;
  };

  const commitDraft = () => {
    const page = Number(draftPage);
    if (!Number.isInteger(page) || !selectPage(page)) {
      setDraftPage(selectedNumber?.toString() ?? "");
    }
  };

  const move = (direction: -1 | 1) => {
    if (selectedNumber === null) {
      if (direction === 1) {
        selectPage(index ? 1 : (legacyPages[0]?.number ?? 0));
      }
      return;
    }
    if (index) {
      selectPage(selectedNumber + direction);
      return;
    }
    const target = legacyPages[selectedLegacyIndex + direction];
    if (target) selectPage(target.number);
  };

  return (
    <div className="flex items-center overflow-hidden rounded-md border border-line bg-surface">
      <Tooltip label="Previous page">
        <button
          type="button"
          onClick={() => move(-1)}
          disabled={!hasPrevious}
          aria-label="Previous page"
          className="shrink-0 border-r border-line px-1.5 py-1.5 text-ink-muted transition-colors
                     enabled:hover:bg-sunken enabled:hover:text-ink disabled:opacity-30"
        >
          <Icon name="chevron-left" className="h-3.5 w-3.5" />
        </button>
      </Tooltip>
      <form
        className="flex min-w-0 flex-1 items-center"
        onSubmit={(event) => {
          event.preventDefault();
          commitDraft();
        }}
      >
        <Tooltip
          label={
            lastPage > 0
              ? `Enter a page from 1 to ${lastPage}`
              : "No pages available"
          }
        >
          <input
            type="text"
            inputMode="numeric"
            pattern="[0-9]*"
            value={draftPage}
            onChange={(event) => setDraftPage(event.target.value)}
            onBlur={() => {
              if (cancelDraft.current) {
                cancelDraft.current = false;
                return;
              }
              commitDraft();
            }}
            onKeyDown={(event) => {
              if (event.key === "Escape") {
                cancelDraft.current = true;
                setDraftPage(selectedNumber?.toString() ?? "");
                event.currentTarget.blur();
              }
            }}
            aria-label="Page number"
            placeholder="Page"
            className="min-w-0 flex-1 bg-transparent px-2 py-1 text-right text-ui-label tabular-nums text-ink
                     placeholder:text-ink-muted"
          />
        </Tooltip>
        <span className="shrink-0 pr-2 text-ui-meta tabular-nums text-ink-muted">
          / {lastPage}
        </span>
      </form>
      <Tooltip label="Next page">
        <button
          type="button"
          onClick={() => move(1)}
          disabled={!hasNext}
          aria-label="Next page"
          className="shrink-0 border-l border-line px-1.5 py-1.5 text-ink-muted transition-colors
                     enabled:hover:bg-sunken enabled:hover:text-ink disabled:opacity-30"
        >
          <Icon name="chevron-right" className="h-3.5 w-3.5" />
        </button>
      </Tooltip>
    </div>
  );
});
