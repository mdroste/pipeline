// The Findings tab already names the list and its total. Keep one row of
// controls above it, and show what narrows the list while filters are active.
import { useRef, useState, type ReactNode } from "react";
import Button from "../../ui/Button";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";
import PaneToolbar from "../../ui/PaneToolbar";
import Popover from "../../ui/Popover";
import Select, { type SelectOption } from "../../ui/Select";
import Spinner from "../../ui/Spinner";
import TextField from "../../ui/TextField";
import { plural } from "../../lib/format";
import { REVISION_STATE_LABELS } from "../../lib/findingState";
import { severityLabel } from "../../lib/reportPresentation";
import { FindingKeyHint } from "./findingKeys";
import { findingsExportLabel } from "./findingNotes";
import {
  QUOTE_CHECK_LABELS,
  quoteCheckPhrase,
  type QuoteCheck,
  type QuoteFilter,
} from "./quoteStatus";
import type { RevisionStatus } from "./ReportRevisions";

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

const NEEDS_CHECKING = "Needs checking";
const QUOTE_OPTIONS: ("needs" | QuoteCheck)[] = [
  "needs",
  "found",
  "partial",
  "not_found",
];

export default function FindingsToolbar({
  filters,
  counts,
  visible,
  severities,
  onChange,
  onExport,
  exportDisabled,
  notesLoading,
  notice,
}: {
  filters: FindingFilters;
  counts: FindingCounts;
  visible: number;
  severities: string[];
  onChange: (next: Partial<FindingFilters>) => void;
  onExport: () => void;
  exportDisabled: boolean;
  notesLoading: boolean;
  /** A notes or export problem, kept in view with the filters. */
  notice?: ReactNode;
}) {
  const filterButton = useRef<HTMLButtonElement>(null);
  const helpButton = useRef<HTMLButtonElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const [panel, setPanel] = useState<"filters" | "keys" | null>(null);
  const narrowed =
    filters.search.trim() !== "" ||
    filters.severity !== "all" ||
    filters.status !== "all" ||
    filters.quote !== "all";
  const statuses = counts.status;
  const quotes = counts.quote;
  const hasFilters = statuses || quotes || filters.quote !== "all";
  const quoteFilter =
    filters.quote === "all"
      ? ""
      : filters.quote === "needs"
        ? NEEDS_CHECKING
        : quoteCheckPhrase(filters.quote);
  return (
    <div className="finding-toolbar sticky top-0 z-ui-sticky border-b border-line bg-surface">
      <PaneToolbar className="gap-1.5 border-b-0 py-2">
        <TextField
          ref={search}
          label="Search findings"
          hideLabel
          value={filters.search}
          onChange={(event) => onChange({ search: event.target.value })}
          placeholder="Search findings and quotes…"
          className="min-w-24 flex-1"
          inputClassName="ui-input--sm"
        />
        <Select
          size="sm"
          label="Filter by severity"
          value={filters.severity}
          options={severities.map((value) =>
            value === "all"
              ? { value, label: "All severities" }
              : {
                  value,
                  label: value === "unrated" ? "Unrated" : severityLabel(value),
                  description: plural(counts.severity[value] ?? 0, "finding"),
                },
          )}
          onChange={(severity) => onChange({ severity })}
        />
        {hasFilters && (
          <>
            <Button
              ref={filterButton}
              size="sm"
              aria-haspopup="dialog"
              aria-expanded={panel === "filters"}
              onClick={() => setPanel(panel === "filters" ? null : "filters")}
            >
              Filters <Icon name="chevron-down" size="sm" />
            </Button>
            <Popover
              open={panel === "filters"}
              onClose={() => setPanel(null)}
              anchorRef={filterButton}
              label="Finding filters"
              width={256}
              className="grid gap-3 p-3 text-ui-label"
            >
              {(quotes || filters.quote !== "all") && (
                <div className="grid gap-1">
                  Quote check
                  <Select<QuoteFilter>
                    size="sm"
                    label="Filter by quote check"
                    value={filters.quote}
                    options={[
                      { value: "all", label: "All quotes" },
                      ...QUOTE_OPTIONS.map((value) => ({
                        value,
                        label:
                          value === "needs"
                            ? NEEDS_CHECKING
                            : QUOTE_CHECK_LABELS[value],
                        badge: String(quotes?.[value] ?? 0),
                      })),
                    ]}
                    onChange={(quote) => onChange({ quote })}
                  />
                </div>
              )}
              {statuses && (
                <div className="grid gap-1">
                  Revision status
                  <Select<StatusFilter>
                    size="sm"
                    label="Filter by revision status"
                    value={filters.status}
                    options={[
                      { value: "all", label: "All statuses" },
                      ...(
                        Object.keys(REVISION_STATE_LABELS) as RevisionStatus[]
                      ).map((value): SelectOption<StatusFilter> => ({
                        value,
                        label: REVISION_STATE_LABELS[value],
                        badge: String(statuses[value]),
                      })),
                    ]}
                    onChange={(status) => onChange({ status })}
                  />
                </div>
              )}
            </Popover>
          </>
        )}
        <Select
          size="sm"
          label="Sort findings"
          tooltip="Sort findings"
          value={filters.sort}
          options={SORT_OPTIONS}
          onChange={(sort) => onChange({ sort })}
        />
        {counts.total > 0 && (
          <>
            <IconButton
              ref={helpButton}
              label="Keyboard shortcuts"
              size="sm"
              aria-haspopup="dialog"
              aria-expanded={panel === "keys"}
              onClick={() => setPanel(panel === "keys" ? null : "keys")}
            >
              <Icon name="help" size="md" />
            </IconButton>
            <Popover
              open={panel === "keys"}
              onClose={() => setPanel(null)}
              anchorRef={helpButton}
              label="Finding shortcuts"
              closeOnFocusOut
              align="end"
              className="p-3"
              width={240}
            >
              <FindingKeyHint revisions={!!statuses} />
            </Popover>
          </>
        )}
        {notesLoading && <Spinner inline label="Loading notes…" />}
        <Button size="sm" onClick={onExport} disabled={exportDisabled}>
          Export {findingsExportLabel(counts.total).toLowerCase()}…
        </Button>
        {narrowed && (
          <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-ui-label text-ink-muted">
            <span role="status" className="tabular-nums">
              {visible} of {counts.total}
            </span>
            {quoteFilter && (
              <Button
                size="sm"
                variant="quiet"
                aria-label={`Remove filter: ${quoteFilter}`}
                onClick={() => {
                  onChange({ quote: "all" });
                  filterButton.current?.focus();
                }}
              >
                {quoteFilter} <Icon name="close" size="sm" />
              </Button>
            )}
            {filters.status !== "all" && (
              <Button
                size="sm"
                variant="quiet"
                aria-label={`Remove filter: ${REVISION_STATE_LABELS[filters.status]}`}
                onClick={() => {
                  onChange({ status: "all" });
                  filterButton.current?.focus();
                }}
              >
                {REVISION_STATE_LABELS[filters.status]}{" "}
                <Icon name="close" size="sm" />
              </Button>
            )}
            <Button
              variant="link"
              size="sm"
              onClick={() => {
                onChange({
                  severity: "all",
                  quote: "all",
                  status: "all",
                  search: "",
                });
                search.current?.focus();
              }}
            >
              Clear filters
            </Button>
          </div>
        )}
      </PaneToolbar>
      {notice && <div className="px-3 pb-2">{notice}</div>}
    </div>
  );
}
