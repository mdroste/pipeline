// The toolbar under Review history's header: status filters with counts,
// search, the other filters behind Filters, Compare and sort. Active filters
// stay visible as removable chips while the controls are closed.
import { Button, Select, TextField } from "../../ui";
import { Icon } from "../../ui/icons";
import type { Project } from "../../lib/reviewCollectionTypes";
import { modelServiceLabel } from "./presentation";
import {
  HISTORY_STATUS_TABS,
  type HistoryFilters,
  type HistoryStatusTab,
} from "./selectors";

const SEARCH_LABEL = "Filter report history";

const SORT_OPTIONS = [
  { value: "newest", label: "Newest first" },
  { value: "oldest", label: "Oldest first" },
  { value: "name", label: "Name" },
];
const DATE_OPTIONS = [
  { value: "all", label: "Any date" },
  { value: "7", label: "Last 7 days" },
  { value: "30", label: "Last 30 days" },
  { value: "365", label: "Last year" },
];

interface Chip {
  label: string;
  clear: () => void;
}

export default function HistoryToolbar({
  filters,
  setFilter,
  clearFilters,
  counts,
  matching,
  total,
  filtersOpen,
  setFiltersOpen,
  compareMode,
  onToggleCompare,
  sortOrder,
  setSortOrder,
  providers,
  designs,
  projects,
}: {
  filters: HistoryFilters;
  setFilter: <K extends keyof HistoryFilters>(
    key: K,
    value: HistoryFilters[K],
  ) => void;
  clearFilters: () => void;
  counts: Record<HistoryStatusTab, number>;
  matching: number;
  total: number;
  filtersOpen: boolean;
  setFiltersOpen: (open: boolean) => void;
  compareMode: boolean;
  onToggleCompare: () => void;
  sortOrder: string;
  setSortOrder: (order: string) => void;
  providers: string[];
  designs: string[];
  projects: Project[];
}) {
  const focusSearch = () =>
    document
      .querySelector<HTMLInputElement>(`[aria-label="${SEARCH_LABEL}"]`)
      ?.focus();
  const chips = [
    filters.query && {
      label: `Search: ${filters.query}`,
      clear: () => setFilter("query", ""),
    },
    filters.provider !== "all" && {
      label: `Model: ${modelServiceLabel(filters.provider)}`,
      clear: () => setFilter("provider", "all"),
    },
    filters.design !== "all" && {
      label: `Workflow: ${filters.design}`,
      clear: () => setFilter("design", "all"),
    },
    filters.collection !== "all" && {
      label: `Collection: ${projects.find((p) => p.id === filters.collection)?.name ?? filters.collection}`,
      clear: () => setFilter("collection", "all"),
    },
    filters.date !== "all" && {
      label:
        DATE_OPTIONS.find((option) => option.value === filters.date)?.label ??
        filters.date,
      clear: () => setFilter("date", "all"),
    },
  ].filter((chip): chip is Chip => Boolean(chip));
  // Filters counts what its panel holds; the search box is always visible.
  const panelFilters = chips.length - (filters.query ? 1 : 0);

  return (
    <>
      <div className="ui-page-toolbar review-history-toolbar">
        <div
          className="ui-page-tabs"
          role="group"
          aria-label="Filter by status"
        >
          {HISTORY_STATUS_TABS.map((tab) => (
            <button
              key={tab.value}
              type="button"
              aria-pressed={filters.status === tab.value}
              onClick={() => setFilter("status", tab.value)}
            >
              {tab.label}
              <span className="review-history-count">{counts[tab.value]}</span>
            </button>
          ))}
        </div>
        <div className="review-history-search">
          <TextField
            type="search"
            label={SEARCH_LABEL}
            hideLabel
            value={filters.query}
            onChange={(event) => setFilter("query", event.target.value)}
            placeholder="Search by name, workflow, or tag…"
          />
          <Button
            aria-expanded={filtersOpen}
            aria-controls="review-history-filters"
            onClick={() => setFiltersOpen(!filtersOpen)}
          >
            Filters{panelFilters > 0 ? ` (${panelFilters})` : ""}
          </Button>
          <Button
            aria-pressed={compareMode}
            className="aria-pressed:bg-sunken"
            onClick={onToggleCompare}
          >
            Compare
          </Button>
          <Select
            label="Sort reports"
            value={sortOrder}
            options={SORT_OPTIONS}
            onChange={setSortOrder}
            align="end"
          />
          {matching < total && (
            <span
              role="status"
              className="text-ui-meta text-ink-muted tabular-nums"
            >
              {matching} of {total}
            </span>
          )}
        </div>
      </div>
      <div
        id="review-history-filters"
        role="group"
        aria-label="Review filters"
        hidden={!filtersOpen}
        className="review-history-filters"
      >
        <Select
          label="Filter by model"
          value={filters.provider}
          onChange={(value) => setFilter("provider", value)}
          options={[
            { value: "all", label: "All models" },
            ...providers.map((provider) => ({
              value: provider,
              label: modelServiceLabel(provider),
            })),
          ]}
          className="w-48 max-w-full"
        />
        <Select
          label="Filter by workflow"
          value={filters.design}
          onChange={(value) => setFilter("design", value)}
          options={[
            { value: "all", label: "All workflows" },
            ...designs.map((design) => ({ value: design, label: design })),
          ]}
          className="w-56 max-w-full"
        />
        <Select
          label="Filter by review collection"
          value={filters.collection}
          onChange={(value) => setFilter("collection", value)}
          options={[
            { value: "all", label: "All review collections" },
            ...projects.map((project) => ({
              value: project.id,
              label: project.name,
            })),
          ]}
          className="w-56 max-w-full"
        />
        <Select
          label="Filter by date"
          value={filters.date}
          onChange={(value) => setFilter("date", value)}
          options={DATE_OPTIONS}
          className="w-40 max-w-full"
        />
      </div>
      {!filtersOpen && chips.length > 0 && (
        <ul aria-label="Active filters" className="review-history-chips">
          {chips.map(({ label, clear }) => (
            <li key={label} className="min-w-0">
              <Button
                size="sm"
                variant="quiet"
                aria-label={`Remove filter: ${label}`}
                className="max-w-full bg-sunken"
                onClick={() => {
                  clear();
                  focusSearch();
                }}
              >
                <span className="truncate">{label}</span>
                <Icon name="close" className="h-3.5 w-3.5 shrink-0" />
              </Button>
            </li>
          ))}
          {matching > 0 && (
            <li>
              <Button
                size="sm"
                variant="quiet"
                onClick={() => {
                  clearFilters();
                  focusSearch();
                }}
              >
                Clear filters
              </Button>
            </li>
          )}
        </ul>
      )}
    </>
  );
}
