// The Findings toolbar: count, search, the severity, status and quote check
// filters with counts, sort order, export, and notes problems. It stays in
// view while the list scrolls.
import type { ReactNode } from "react";
import Button from "../../ui/Button";
import SegmentedControl from "../../ui/SegmentedControl";
import Select from "../../ui/Select";
import Spinner from "../../ui/Spinner";
import { severityLabel } from "../../lib/reportPresentation";
import type { QuoteFilter } from "./quoteStatus";
import { REVISION_STATUS_LABELS, type RevisionStatus } from "./ReportRevisions";

export type SortOrder = "report" | "severity";
const SORT_OPTIONS: { value: SortOrder; label: string }[] = [
  { value: "report", label: "Report order" },
  { value: "severity", label: "Severity" },
];

export type StatusFilter = "all" | RevisionStatus;

export interface FindingFilters {
  severity: string;
  status: StatusFilter;
  quote: QuoteFilter;
  search: string;
  sort: SortOrder;
}

export interface FindingCounts {
  total: number;
  severity: Record<string, number>;
  /** Null outside a linked project. */
  status: Record<RevisionStatus, number> | null;
  /** Null when no quotation was checked. */
  quote: Record<Exclude<QuoteFilter, "all">, number> | null;
}

const withCount = (label: string, count: number) => `${label} ${count}`;

export default function FindingsToolbar({
  filters,
  counts,
  severities,
  onChange,
  onExport,
  exportDisabled,
  notesLoading,
  notice,
  keyHint,
}: {
  filters: FindingFilters;
  counts: FindingCounts;
  severities: string[];
  onChange: (next: Partial<FindingFilters>) => void;
  onExport: () => void;
  exportDisabled: boolean;
  notesLoading: boolean;
  /** A notes or export problem, kept in view with the filters. */
  notice?: ReactNode;
  keyHint: ReactNode;
}) {
  const statusOptions: { value: StatusFilter; label: string }[] | null =
    counts.status
      ? [
          { value: "all", label: "All statuses" },
          ...(Object.keys(REVISION_STATUS_LABELS) as RevisionStatus[]).map(
            (status): { value: StatusFilter; label: string } => ({
              value: status,
              label: withCount(
                REVISION_STATUS_LABELS[status],
                counts.status![status],
              ),
            }),
          ),
        ]
      : null;
  const quoteOptions =
    counts.quote || filters.quote !== "all"
      ? [
          { value: "all" as const, label: "All quotes" },
          {
            value: "needs" as const,
            label: withCount("Needs checking", counts.quote?.needs ?? 0),
          },
          {
            value: "found" as const,
            label: withCount("Quote found", counts.quote?.found ?? 0),
          },
          {
            value: "partial" as const,
            label: withCount("Partial match", counts.quote?.partial ?? 0),
          },
          {
            value: "not_found" as const,
            label: withCount("Quote not found", counts.quote?.not_found ?? 0),
          },
        ]
      : null;
  return (
    <div className="sticky top-0 z-ui-sticky space-y-2 border-b border-line bg-surface px-4 py-3">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <h2 className="text-ui-title font-semibold text-ink">
          Findings ({counts.total})
        </h2>
        <input
          aria-label="Search findings"
          value={filters.search}
          onChange={(event) => onChange({ search: event.target.value })}
          placeholder="Search findings and quotes…"
          className="ui-input min-w-48 flex-1 py-1 text-ui-label"
        />
        <div className="ml-auto flex items-center gap-3 text-ui-meta text-ink-muted">
          {notesLoading && <Spinner inline label="Loading notes…" />}
          <Button size="sm" onClick={onExport} disabled={exportDisabled}>
            Export findings
          </Button>
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2 text-ui-label text-ink-muted">
        <SegmentedControl
          label="Filter by severity"
          value={filters.severity}
          options={severities.map((value) => ({
            value,
            label: withCount(
              value === "all"
                ? "All"
                : value === "unrated"
                  ? "Unrated"
                  : severityLabel(value),
              value === "all" ? counts.total : (counts.severity[value] ?? 0),
            ),
          }))}
          onChange={(severity) => onChange({ severity })}
        />
        {statusOptions && (
          <Select
            size="sm"
            label="Filter by revision status"
            value={filters.status}
            options={statusOptions}
            onChange={(status) => onChange({ status })}
          />
        )}
        {quoteOptions && (
          <Select
            size="sm"
            label="Filter by quote check"
            value={filters.quote}
            options={quoteOptions}
            onChange={(quote) => onChange({ quote })}
          />
        )}
        <span className="flex items-center gap-1.5">
          Sort
          <SegmentedControl
            label="Sort findings"
            value={filters.sort}
            options={SORT_OPTIONS}
            onChange={(sort) => onChange({ sort })}
          />
        </span>
      </div>
      {keyHint}
      {notice}
    </div>
  );
}
