// A report too long to render at once, shown one part at a time. The parts
// appear as groups in the reader's contents, and the reader's one find bar
// names the other parts that contain its text; above the reader there is
// only a thin row to move between parts.
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { splitReport } from "../../lib/reportChunks";
import type {
  PreparedReport,
  ReportNavigationEntry,
} from "../../lib/reportNavigation";
import { prepareReport } from "../../lib/reportNavigation";
import { applyHighlights, clearHighlights } from "../../hooks/useFindBar";
import Select from "../../ui/Select";

/** What the reader of one part needs to know about the others. */
export interface ReportParts {
  current: number;
  titles: string[];
  /** Every part's headings and findings, with the part each is in. */
  contents: { entry: ReportNavigationEntry; page: number }[];
  open: (page: number, entry?: ReportNavigationEntry) => void;
  /** The parts whose text contains the query. */
  matching: (query: string) => number[];
  /** Opens a part with its find bar set to the query. */
  find: (page: number, query: string) => void;
}

function PlainPart({ markdown, query }: { markdown: string; query?: string }) {
  const ref = useRef<HTMLPreElement>(null);
  useEffect(() => {
    const element = ref.current;
    if (!element) return;
    clearHighlights(element);
    if (query)
      applyHighlights(element, query).marks[0]?.scrollIntoView?.({
        block: "center",
      });
    return () => clearHighlights(element);
  }, [query, markdown]);
  return (
    <div className="h-full overflow-auto p-5">
      <p className="mb-3 text-ui-meta text-ink-muted">
        This large block is shown as source text.
      </p>
      <pre ref={ref} className="whitespace-pre-wrap break-words text-ui-body">
        {markdown}
      </pre>
    </div>
  );
}

/** Only the selected part is rendered; all parts stay available to find and contents. */
export default function PagedReport({
  markdown,
  scrollRequest,
  render,
}: {
  markdown: string;
  scrollRequest?: { key: number; heading: string } | null;
  render: (
    markdown: string,
    request?: { key: number; heading: string },
    findRequest?: { key: number; query: string },
    /** The shown part, already prepared for the contents. */
    prepared?: PreparedReport,
    allIssues?: PreparedReport["index"]["issues"],
    parts?: ReportParts,
  ) => ReactNode;
}) {
  const chunks = useMemo(() => splitReport(markdown), [markdown]);
  const [page, setPage] = useState(0);
  const [target, setTarget] = useState<{ key: number; heading: string }>();
  const [findRequest, setFindRequest] = useState<{
    key: number;
    query: string;
  }>();
  const selected = Math.min(page, chunks.length - 1);
  const current = chunks[selected];
  // Every part is prepared once for the contents; the shown part reuses it.
  const documents = useMemo(
    () =>
      chunks.map((chunk) =>
        chunk.plain ? null : prepareReport(chunk.markdown),
      ),
    [chunks],
  );
  const contents = useMemo(
    () =>
      documents.flatMap((document, page) =>
        document
          ? document.index.entries.map((entry) => ({ entry, page }))
          : [],
      ),
    [documents],
  );
  // Ranked Paper Review numbers are unique across parts. Its outline can
  // use the existing cross-part anchor handler without rendering other parts.
  const allIssues = useMemo(
    () => documents.flatMap((document) => document?.index.issues ?? []),
    [documents],
  );
  const lowered = useMemo(
    () => chunks.map((chunk) => chunk.markdown.toLocaleLowerCase()),
    [chunks],
  );
  const open = (page: number, entry?: ReportNavigationEntry) => {
    setPage(page);
    setFindRequest(undefined);
    setTarget(entry ? { key: Date.now(), heading: entry.text } : undefined);
  };
  useEffect(() => {
    setPage(0);
    setTarget(undefined);
  }, [markdown]);
  const parts: ReportParts = {
    current: selected,
    titles: chunks.map((chunk) => chunk.title),
    contents,
    open,
    matching: (query) => {
      const needle = query.trim().toLocaleLowerCase();
      return needle
        ? lowered.flatMap((text, page) => (text.includes(needle) ? [page] : []))
        : [];
    },
    find: (page, query) => {
      open(page);
      setFindRequest({ key: Date.now(), query });
    },
  };
  // Keyed on the request's values: a parent that rebuilds the same request
  // on every render must not pull the reader back to its part.
  const requestKey = scrollRequest?.key;
  const requestHeading = scrollRequest?.heading;
  useEffect(() => {
    if (requestKey === undefined || requestHeading === undefined) return;
    const match = contents.find(({ entry }) => entry.text === requestHeading);
    if (match) {
      setPage(match.page);
      setTarget({ key: requestKey, heading: requestHeading });
    }
  }, [requestKey, requestHeading, contents]);
  return (
    <div
      className="flex h-full min-h-0 flex-col"
      onClickCapture={(event) => {
        const anchor =
          event.target instanceof Element
            ? event.target.closest("a[href^='#']")
            : null;
        if (!anchor) return;
        let id: string;
        try {
          id = decodeURIComponent(anchor.getAttribute("href")!.slice(1));
        } catch {
          return;
        }
        // Heading ids repeat across parts, so a target in this part wins.
        const root = event.currentTarget;
        if (
          Array.from(root.querySelectorAll("[id]")).some(
            (element) => element.id === id,
          )
        )
          return;
        const match =
          contents.find(({ entry }) => id === entry.id) ??
          contents.reduce<(typeof contents)[number] | undefined>(
            (best, item) =>
              id.endsWith("-" + item.entry.id) &&
              (!best || item.entry.id.length > best.entry.id.length)
                ? item
                : best,
            undefined,
          );
        if (match && match.page !== selected) {
          event.preventDefault();
          event.stopPropagation();
          open(match.page, match.entry);
        }
      }}
    >
      <nav
        aria-label="Report parts"
        className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line bg-surface px-4 py-2 text-ui-label text-ink-muted"
      >
        <div className="flex min-w-0 items-center gap-2">
          Part
          <Select
            label="Report part"
            size="sm"
            className="max-w-64"
            value={String(selected)}
            onChange={(value) => open(Number(value))}
            options={chunks.map((chunk, index) => ({
              value: String(index),
              label: `${index + 1}. ${chunk.title}`,
            }))}
          />
        </div>
        <span className="tabular-nums">
          {selected + 1} of {chunks.length}
        </span>
        <span className="ml-auto flex items-center gap-1">
          <button
            type="button"
            className="ui-page-button"
            disabled={selected === 0}
            onClick={() => open(selected - 1)}
          >
            Previous part
          </button>
          <button
            type="button"
            className="ui-page-button"
            disabled={selected === chunks.length - 1}
            onClick={() => open(selected + 1)}
          >
            Next part
          </button>
        </span>
      </nav>
      <div className="min-h-0 flex-1" key={selected}>
        {current.plain ? (
          <PlainPart markdown={current.markdown} query={findRequest?.query} />
        ) : (
          render(
            current.markdown,
            target,
            findRequest,
            documents[selected] ?? undefined,
            allIssues,
            parts,
          )
        )}
      </div>
    </div>
  );
}
